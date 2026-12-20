
var<private> p_dst: array<u32, 128>;
var<private> p_src: array<u32, 128>;
var<private> p_mask: array<u32, 128>;

fn d_get(i: u32) -> u32 { return p_dst[i]; }
fn d_set(i: u32, v: u32) { p_dst[i] = v; }
fn s_get(i: u32) -> u32 { return p_src[i]; }
fn m_get(i: u32) -> u32 { return p_mask[i]; }

fn read_dst_bgra(px: i32, py: i32) -> array<u32, 4> {
    let cx = clamp(px, 0, i32(u.dst_w) - 1);
    let cy = clamp(py, 0, i32(u.dst_h) - 1);
    let v = textureLoad(dst_tex, vec2<i32>(cx, cy), 0);
    return array<u32, 4>(
        u32(round(v.z * 255.0)),
        u32(round(v.y * 255.0)),
        u32(round(v.x * 255.0)),
        u32(round(v.w * 255.0)),
    );
}

fn load_private(py: i32, byte_lo: u32, byte_hi: u32, p_offset: u32, masked: bool) {
    let integral = (u.flags & 512u) != 0u;
    var i = byte_lo;
    loop {
        if (i >= byte_hi) { break; }
        let px = u.clip_x0 + i32(i / 4u);
        let pos_px = f32(px) + 0.5;
        let dxf = select(pos_px - u.left, u.left - pos_px, (u.flags & 4u) != 0u);
        let dyf = select(f32(py) + 0.5 - u.top, u.top - (f32(py) + 0.5), (u.flags & 8u) != 0u);
        let s_rgba = sample_src_exact(dxf, dyf, integral);
        let d_bgra = read_dst_bgra(px, py);
        let w = p_offset + (i - byte_lo);
        p_dst[w] = d_bgra[0];
        p_dst[w + 1u] = d_bgra[1];
        p_dst[w + 2u] = d_bgra[2];
        p_dst[w + 3u] = d_bgra[3];
        p_src[w] = s_rgba[2];
        p_src[w + 1u] = s_rgba[1];
        p_src[w + 2u] = s_rgba[0];
        p_src[w + 3u] = s_rgba[3];
        if (masked) {
            let m_rgba = sample_mask_exact(dxf, dyf, integral);
            p_mask[w] = m_rgba[2];
            p_mask[w + 1u] = m_rgba[1];
            p_mask[w + 2u] = m_rgba[0];
            p_mask[w + 3u] = m_rgba[3];
        }
        i += 4u;
    }
}

fn store_private(py: i32, seg_a: u32, seg_b: u32, p_offset: u32) {
    var g = seg_a;
    loop {
        if (g >= seg_b) { break; }
        let w = p_offset + (g - seg_a);
        let b = f32(p_dst[w]) / 255.0;
        let gg = f32(p_dst[w + 1u]) / 255.0;
        let r = f32(p_dst[w + 2u]) / 255.0;
        let a = f32(p_dst[w + 3u]) / 255.0;
        let px = u.clip_x0 + i32(g / 4u);
        textureStore(out_tex, vec2<i32>(px, py), vec4<f32>(r, gg, b, a));
        g += 4u;
    }
}

fn unmasked_pro_len(dst_byte_offset: u32, bc: u32, mode_code: u32, pixel_alpha: bool, layer_a: i32) -> u32 {
    let full = layer_a >= 256;
    if (!pixel_alpha) {
        if (mode_code == 0u && !full) { return min(bc, (8u - (dst_byte_offset & 7u)) & 7u); }
        if (mode_code == 1u && full) { return min(bc, (8u - (dst_byte_offset & 7u)) & 7u); }
        return 0u;
    }
    if (mode_code == 0u) { return min(bc, dst_byte_offset & 4u); }
    return 0u;
}

@compute @workgroup_size(64)
fn exact_compose_main(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) tid: u32) {
    let bc = u.clip_w * 4u;
    let masked = (u.flags & 2u) != 0u;
    let pixel_alpha = (u.flags & 1u) != 0u;
    let mode_code = u.mode_code;
    let layer_a = u.layer_a;
    let t = u.t;
    let ta = u.ta;

    let seg_q = 8u;
    let warm_q = 4u;
    let ry = wid.y;
    let py = u.clip_y0 + i32(ry);
    if (py < 0 || py >= i32(u.dst_h)) { return; }

    let row_byte_off = u32(((py * i32(u.dst_w)) + u.clip_x0) * 4);
    var pro: u32 = 0u;
    var body_end: u32 = (bc >> 3u) << 3u;
    if (!masked) {
        pro = unmasked_pro_len(row_byte_off, bc, mode_code, pixel_alpha, layer_a);
        body_end = pro + (((bc - pro) >> 3u) << 3u);
    }
    let qwords = (body_end - pro) >> 3u;
    let nseg = max(1u, (qwords + seg_q - 1u) / seg_q);

        let s = wid.x * 64u + tid;
    if (s >= nseg) { return; }

    let seg_a = select(pro + s * seg_q * 8u, 0u, s == 0u);
    let seg_b = select(pro + (s + 1u) * seg_q * 8u, bc, s + 1u == nseg);

    if (s == 0u) {
        let slot = bitcast<i32>(u32(layer_a & 0xffff) << 16u) >> 24;
        let carry_masked = masked && !pixel_alpha && mode_code == 0u && slot == 1 && ta != 256;
        let carry_unmasked = !masked && pixel_alpha && mode_code == 0u && layer_a >= 256 && (u.flags & 256u) == 0u;
        var mm1_cur = U64Pair(0u, 0u);
        var mm3_cur = U64Pair(0u, 0u);
        if ((carry_masked || carry_unmasked) && ry > 0u) {
            let prev_py = py - 1;
            let prev_row_byte_off = u32(((prev_py * i32(u.dst_w)) + u.clip_x0) * 4);
            let prev_pro = select(unmasked_pro_len(prev_row_byte_off, bc, mode_code, pixel_alpha, layer_a), 0u, masked);
            let prev_body_end = prev_pro + (((bc - prev_pro) >> 3u) << 3u);
            if (prev_body_end >= prev_pro + 32u) {
                let qp = prev_body_end - 32u;
                load_private(prev_py, qp, prev_body_end, 0u, masked);
                if (masked) {
                    mm1_cur = engine_masked_row(mode_code, pixel_alpha, layer_a, t, ta, 32u, mm1_cur);
                } else {
                    mm3_cur = engine_unmasked_row(mode_code, pixel_alpha, layer_a, 0u, 32u, (u.flags & 256u) == 0u, mm3_cur);
                }

            }
        }
        load_private(py, 0u, seg_b, 0u, masked);
        if (masked) {
            engine_masked_row(mode_code, pixel_alpha, layer_a, t, ta, seg_b, mm1_cur);
        } else {
            engine_unmasked_row(mode_code, pixel_alpha, layer_a, row_byte_off, seg_b, (u.flags & 256u) == 0u, mm3_cur);
        }
        store_private(py, 0u, seg_b, 0u);
        return;
    }

    let s0 = seg_a - warm_q * 8u;
    let local_len = seg_b - s0;
    load_private(py, s0, seg_b, 0u, masked);
    if (masked) {
        engine_masked_row(mode_code, pixel_alpha, layer_a, t, ta, local_len, U64Pair(0u, 0u));
    } else {
        engine_unmasked_row(mode_code, pixel_alpha, layer_a, 0u, local_len, (u.flags & 256u) == 0u, U64Pair(0u, 0u));
    }
    store_private(py, seg_a, seg_b, seg_a - s0);
}
