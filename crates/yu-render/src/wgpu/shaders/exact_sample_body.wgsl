struct ExactParams {
    dst_w: u32,
    dst_h: u32,
    src_tex_w: u32,
    src_tex_h: u32,
    mask_tex_w: u32,
    mask_tex_h: u32,
    clip_x0: i32,
    clip_y0: i32,
    clip_w: u32,
    clip_h: u32,
    layer_a: i32,
    mode_code: u32,
    flags: u32,
    t: i32,
    ta: i32,
    pad0: u32,
    left: f32,
    top: f32,
    dest_w: f32,
    dest_h: f32,
    uv0: f32,
    uv1: f32,
    uv2: f32,
    uv3: f32,
};

@group(0) @binding(0) var out_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_tex: texture_2d<f32>;
@group(0) @binding(3) var<uniform> u: ExactParams;
@group(0) @binding(4) var tbl0: texture_2d<u32>;
@group(0) @binding(5) var tbl1: texture_2d<u32>;
@group(0) @binding(6) var tbl2: texture_2d<u32>;
@group(0) @binding(7) var tbl3: texture_2d<u32>;
@group(0) @binding(8) var<storage, read_write> buf_dst: array<u32>;
@group(0) @binding(9) var<storage, read_write> buf_src: array<u32>;
@group(0) @binding(10) var<storage, read_write> buf_mask: array<u32>;
@group(0) @binding(11) var dst_tex: texture_2d<f32>;
@group(0) @binding(12) var<storage, read_write> row_states: array<u32>;

struct Pair64 {
    lo: u32,
    hi: u32,
}

fn mul_u32_wide(a: u32, b: u32) -> Pair64 {
    let a0 = a & 0xffffu;
    let a1 = a >> 16u;
    let b0 = b & 0xffffu;
    let b1 = b >> 16u;
    let p0 = a0 * b0;
    let p1 = a0 * b1;
    let p2 = a1 * b0;
    let p3 = a1 * b1;
    let mid = (p0 >> 16u) + (p1 & 0xffffu) + (p2 & 0xffffu);
    let lo = (p0 & 0xffffu) | ((mid & 0xffffu) << 16u);
    let hi = p3 + (p1 >> 16u) + (p2 >> 16u) + (mid >> 16u);
    return Pair64(lo, hi);
}

fn add_pair_pair(a: Pair64, b: Pair64) -> Pair64 {
    let lo = a.lo + b.lo;
    let carry = select(0u, 1u, lo < a.lo);
    return Pair64(lo, a.hi + b.hi + carry);
}

fn add_pair_u32(a: Pair64, b: u32) -> Pair64 {
    let lo = a.lo + b;
    let carry = select(0u, 1u, lo < a.lo);
    return Pair64(lo, a.hi + carry);
}

fn mul_pair_u32(p: Pair64, m: u32) -> Pair64 {
    let hi_part = mul_u32_wide(p.hi, m);
    let lo_part = mul_u32_wide(p.lo, m);
    return Pair64(lo_part.lo, lo_part.hi + hi_part.lo);
}

fn axis_sample_i(dx: u32, dest_len: u32, src_len: u32) -> array<u32, 2> {
    let a = 2u * dx + 1u;
    let small = a * src_len;
    let q0 = small / dest_len;
    let rem = small % dest_len;
    let q = q0 * 32768u + (rem * 32768u) / dest_len;
    if (q <= 32768u) {
        return array<u32, 2>(0u, 0u);
    }
    let t16 = q - 32768u;
    let index = t16 >> 16u;
    if (index >= src_len) {
        return array<u32, 2>(src_len - 1u, 0u);
    }
    return array<u32, 2>(index, t16 & 0xffffu);
}

fn mix4_linear(c00: array<u32, 4>, c10: array<u32, 4>, c01: array<u32, 4>, c11: array<u32, 4>, fx: u32, fy: u32) -> array<u32, 4> {
    let wx0 = 65536u - fx;
    let wy0 = 65536u - fy;
    let wx1 = fx;
    let wy1 = fy;
    let w00 = mul_u32_wide(wx0, wy0);
    let w10 = mul_u32_wide(wx1, wy0);
    let w01 = mul_u32_wide(wx0, wy1);
    let w11 = mul_u32_wide(wx1, wy1);
    var out: array<u32, 4>;
    for (var c = 0u; c < 4u; c++) {
        var sum = Pair64(0u, 0u);
        sum = add_pair_pair(sum, mul_pair_u32(w00, c00[c]));
        sum = add_pair_pair(sum, mul_pair_u32(w10, c10[c]));
        sum = add_pair_pair(sum, mul_pair_u32(w01, c01[c]));
        sum = add_pair_pair(sum, mul_pair_u32(w11, c11[c]));
        sum = add_pair_u32(sum, 2147483648u);
        out[c] = min(sum.hi, 255u);
    }
    return out;
}

fn mix_subpixel_f32(c00: array<u32, 4>, c10: array<u32, 4>, c01: array<u32, 4>, c11: array<u32, 4>, fx: f32, fy: f32) -> array<u32, 4> {
    var out: array<u32, 4>;
    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;
    for (var c = 0u; c < 4u; c++) {
        let v = f32(c00[c]) * w00 + f32(c10[c]) * w10 + f32(c01[c]) * w01 + f32(c11[c]) * w11;
        out[c] = u32(clamp(round(v), 0.0, 255.0));
    }
    return out;
}

fn read_src_rgba(x: i32, y: i32) -> array<u32, 4> {
    let cx = clamp(x, 0, i32(u.src_tex_w) - 1);
    let cy = clamp(y, 0, i32(u.src_tex_h) - 1);
    let v = textureLoad(src_tex, vec2<i32>(cx, cy), 0);
    return array<u32, 4>(
        u32(round(v.x * 255.0)),
        u32(round(v.y * 255.0)),
        u32(round(v.z * 255.0)),
        u32(round(v.w * 255.0)),
    );
}

fn read_mask_rgba(x: i32, y: i32) -> array<u32, 4> {
    if (u.mask_tex_w == 0u || u.mask_tex_h == 0u) {
        return array<u32, 4>(0u, 0u, 0u, 255u);
    }
    let cx = clamp(x, 0, i32(u.mask_tex_w) - 1);
    let cy = clamp(y, 0, i32(u.mask_tex_h) - 1);
    let v = textureLoad(mask_tex, vec2<i32>(cx, cy), 0);
    return array<u32, 4>(
        u32(round(v.x * 255.0)),
        u32(round(v.y * 255.0)),
        u32(round(v.z * 255.0)),
        u32(round(v.w * 255.0)),
    );
}

fn dim_abs_u(v: f32) -> u32 {
    return u32(max(abs(v), 1.0));
}

fn sample_src_exact(dxf: f32, dyf: f32, integral: bool) -> array<u32, 4> {
    let tw = u.src_tex_w;
    let th = u.src_tex_h;
    let dest_w_u = dim_abs_u(u.dest_w);
    let dest_h_u = dim_abs_u(u.dest_h);
    if (tw == 0u || th == 0u || u.dest_w == 0.0 || u.dest_h == 0.0) {
        return array<u32, 4>(0u, 0u, 0u, 0u);
    }
    let linear = (u.flags & 16u) != 0u;
    let full_uv = abs(u.uv0) < 1e-6 && abs(u.uv1) < 1e-6 && abs(u.uv2 - 1.0) < 1e-6 && abs(u.uv3 - 1.0) < 1e-6;
    if (full_uv) {
        if (integral) {
            let dx = u32(max(dxf, 0.0));
            let dy = u32(max(dyf, 0.0));
            if (!linear) {
                let sx = min(((2u * dx + 1u) * tw) / (2u * dest_w_u), tw - 1u);
                let sy = min(((2u * dy + 1u) * th) / (2u * dest_h_u), th - 1u);
                return read_src_rgba(i32(sx), i32(sy));
            }
            let ax = axis_sample_i(dx, dest_w_u, tw);
            let ay = axis_sample_i(dy, dest_h_u, th);
            let x0 = ax[0];
            let y0 = ay[0];
            let x1 = min(x0 + 1u, tw - 1u);
            let y1 = min(y0 + 1u, th - 1u);
            let c00 = read_src_rgba(i32(x0), i32(y0));
            let c10 = read_src_rgba(i32(x1), i32(y0));
            let c01 = read_src_rgba(i32(x0), i32(y1));
            let c11 = read_src_rgba(i32(x1), i32(y1));
            return mix4_linear(c00, c10, c01, c11, ax[1], ay[1]);
        }
        if (u.dest_w <= 0.0 || u.dest_h <= 0.0) {
            return array<u32, 4>(0u, 0u, 0u, 0u);
        }
        let sx = dxf * f32(tw) / u.dest_w - 0.5;
        let sy = dyf * f32(th) / u.dest_h - 0.5;
        let max_x = f32(i32(tw) - 1);
        let max_y = f32(i32(th) - 1);
        if (!linear) {
            return read_src_rgba(i32(clamp(floor(sx + 0.5), 0.0, max_x)), i32(clamp(floor(sy + 0.5), 0.0, max_y)));
        }
        let xf = clamp(sx, 0.0, max_x);
        let yf = clamp(sy, 0.0, max_y);
        let x0f = floor(xf);
        let y0f = floor(yf);
        let fx = xf - x0f;
        let fy = yf - y0f;
        let x0 = u32(x0f);
        let y0 = u32(y0f);
        let x1 = min(x0 + 1u, tw - 1u);
        let y1 = min(y0 + 1u, th - 1u);
        let c00 = read_src_rgba(i32(x0), i32(y0));
        let c10 = read_src_rgba(i32(x1), i32(y0));
        let c01 = read_src_rgba(i32(x0), i32(y1));
        let c11 = read_src_rgba(i32(x1), i32(y1));
        return mix_subpixel_f32(c00, c10, c01, c11, fx, fy);
    }
    let span_u = u.uv2 - u.uv0;
    let span_v = u.uv3 - u.uv1;
    let rel_x = dxf / u.dest_w;
    let rel_y = dyf / u.dest_h;
    let u_coord = (u.uv0 + rel_x * span_u) * f32(tw);
    let v_coord = (u.uv1 + rel_y * span_v) * f32(th);
    let u_min_px = min(u.uv0, u.uv2) * f32(tw);
    let u_max_px = max(u.uv0, u.uv2) * f32(tw) - 1.0;
    let v_min_px = min(u.uv1, u.uv3) * f32(th);
    let v_max_px = max(u.uv1, u.uv3) * f32(th) - 1.0;
    if (!linear) {
        let px = i32(clamp(floor(u_coord), u_min_px, u_max_px));
        let py = i32(clamp(floor(v_coord), v_min_px, v_max_px));
        return read_src_rgba(px, py);
    }
    let uc = clamp(u_coord - 0.5, u_min_px, u_max_px);
    let vc = clamp(v_coord - 0.5, v_min_px, v_max_px);
    let x0f = floor(uc);
    let y0f = floor(vc);
    let fx = uc - x0f;
    let fy = vc - y0f;
    let x0 = i32(x0f);
    let y0 = i32(y0f);
    let x1 = min(x0 + 1, i32(u_max_px));
    let y1 = min(y0 + 1, i32(v_max_px));
    let c00 = read_src_rgba(x0, y0);
    let c10 = read_src_rgba(x1, y0);
    let c01 = read_src_rgba(x0, y1);
    let c11 = read_src_rgba(x1, y1);
    return mix_subpixel_f32(c00, c10, c01, c11, fx, fy);
}

fn sample_mask_exact(dxf: f32, dyf: f32, integral: bool) -> array<u32, 4> {
    let mw = u.mask_tex_w;
    let mh = u.mask_tex_h;
    if (mw == 0u || mh == 0u) {
        return array<u32, 4>(0u, 0u, 0u, 255u);
    }
    let linear = (u.flags & 16u) != 0u;
    let mut_dxf = select(dxf, u.dest_w - dxf, (u.flags & 64u) != 0u);
    let mut_dyf = select(dyf, u.dest_h - dyf, (u.flags & 128u) != 0u);
    let dest_w_u = dim_abs_u(u.dest_w);
    let dest_h_u = dim_abs_u(u.dest_h);
    var out: array<u32, 4>;
    if (integral && dest_w_u == mw && dest_h_u == mh) {
        let mx = min(u32(max(mut_dxf, 0.0)), mw - 1u);
        let my = min(u32(max(mut_dyf, 0.0)), mh - 1u);
        out = read_mask_rgba(i32(mx), i32(my));
    } else if (integral) {
        let dx = u32(max(mut_dxf, 0.0));
        let dy = u32(max(mut_dyf, 0.0));
        if (!linear) {
            let sx = min(((2u * dx + 1u) * mw) / (2u * dest_w_u), mw - 1u);
            let sy = min(((2u * dy + 1u) * mh) / (2u * dest_h_u), mh - 1u);
            out = read_mask_rgba(i32(sx), i32(sy));
        } else {
            let ax = axis_sample_i(dx, dest_w_u, mw);
            let ay = axis_sample_i(dy, dest_h_u, mh);
            let x0 = ax[0];
            let y0 = ay[0];
            let x1 = min(x0 + 1u, mw - 1u);
            let y1 = min(y0 + 1u, mh - 1u);
            let c00 = read_mask_rgba(i32(x0), i32(y0));
            let c10 = read_mask_rgba(i32(x1), i32(y0));
            let c01 = read_mask_rgba(i32(x0), i32(y1));
            let c11 = read_mask_rgba(i32(x1), i32(y1));
            out = mix4_linear(c00, c10, c01, c11, ax[1], ay[1]);
        }
    } else {
        if (u.dest_w <= 0.0 || u.dest_h <= 0.0) {
            out = array<u32, 4>(0u, 0u, 0u, 0u);
        } else {
            let sx = mut_dxf * f32(mw) / u.dest_w - 0.5;
            let sy = mut_dyf * f32(mh) / u.dest_h - 0.5;
            let max_x = f32(i32(mw) - 1);
            let max_y = f32(i32(mh) - 1);
            if (!linear) {
                out = read_mask_rgba(i32(clamp(floor(sx + 0.5), 0.0, max_x)), i32(clamp(floor(sy + 0.5), 0.0, max_y)));
            } else {
                let xf = clamp(sx, 0.0, max_x);
                let yf = clamp(sy, 0.0, max_y);
                let x0f = floor(xf);
                let y0f = floor(yf);
                let fx = xf - x0f;
                let fy = yf - y0f;
                let x0 = u32(x0f);
                let y0 = u32(y0f);
                let x1 = min(x0 + 1u, mw - 1u);
                let y1 = min(y0 + 1u, mh - 1u);
                let c00 = read_mask_rgba(i32(x0), i32(y0));
                let c10 = read_mask_rgba(i32(x1), i32(y0));
                let c01 = read_mask_rgba(i32(x0), i32(y1));
                let c11 = read_mask_rgba(i32(x1), i32(y1));
                out = mix_subpixel_f32(c00, c10, c01, c11, fx, fy);
            }
        }
    }
    if ((u.flags & 32u) != 0u) {
        for (var c = 0u; c < 3u; c++) {
            out[c] = 255u - out[c];
        }
    }
    return out;
}


fn rgba_to_bgra4(rgba: array<u32, 4>) -> array<u32, 4> {
    return array<u32, 4>(rgba[2], rgba[1], rgba[0], rgba[3]);
}

fn dst_clip_w_u() -> u32 {
    return u.clip_w;
}

fn read_dst_rgba_from_tex(x: i32, y: i32) -> array<u32, 4> {
    let cx = clamp(x, 0, i32(u.dst_w) - 1);
    let cy = clamp(y, 0, i32(u.dst_h) - 1);
    let v = textureLoad(dst_tex, vec2<i32>(cx, cy), 0);
    return array<u32, 4>(
        u32(round(v.x * 255.0)),
        u32(round(v.y * 255.0)),
        u32(round(v.z * 255.0)),
        u32(round(v.w * 255.0)),
    );
}

@compute @workgroup_size(64)
fn sample_rows(@builtin(global_invocation_id) gid: vec3<u32>) {
    let bc = dst_clip_w_u() * 4u;
    let total = u.clip_h * dst_clip_w_u();
    let idx = gid.x;
    if (idx >= total) { return; }
    let cw = dst_clip_w_u();
    let ry = idx / cw;
    let cx = idx % cw;
    let py = u.clip_y0 + i32(ry);
    let px = u.clip_x0 + i32(cx);
    let integral = (u.flags & 512u) != 0u;
    let d_rgba = read_dst_rgba_from_tex(px, py);
    let dxf = select(f32(px) + 0.5 - u.left, u.left - (f32(px) + 0.5), (u.flags & 4u) != 0u);
    let dyf = select(f32(py) + 0.5 - u.top, u.top - (f32(py) + 0.5), (u.flags & 8u) != 0u);
    let s_rgba = sample_src_exact(dxf, dyf, integral);
    let o = ry * bc + cx * 4u;
    buf_dst[o] = d_rgba[2];
    buf_dst[o + 1u] = d_rgba[1];
    buf_dst[o + 2u] = d_rgba[0];
    buf_dst[o + 3u] = d_rgba[3];
    let sb = rgba_to_bgra4(s_rgba);
    buf_src[o] = sb[0];
    buf_src[o + 1u] = sb[1];
    buf_src[o + 2u] = sb[2];
    buf_src[o + 3u] = sb[3];
    if ((u.flags & 2u) != 0u) {
        let m_rgba = sample_mask_exact(dxf, dyf, integral);
        let mb = rgba_to_bgra4(m_rgba);
        buf_mask[o] = mb[0];
        buf_mask[o + 1u] = mb[1];
        buf_mask[o + 2u] = mb[2];
        buf_mask[o + 3u] = mb[3];
    }
}
