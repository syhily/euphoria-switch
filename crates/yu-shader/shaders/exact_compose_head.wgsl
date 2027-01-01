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
@group(0) @binding(8) var dst_tex: texture_2d<f32>;
@group(0) @binding(9) var<storage, read_write> prefixes: array<vec4u>;

fn rgba(v: vec4f) -> vec4u {
    return vec4u(round(v * 255.0));
}

fn store_pixel(p: vec2i, color: vec4u) {
    textureStore(out_tex, p, vec4f(color & vec4u(255)) / 255.0);
}

fn local_position(p: vec2i) -> vec2f {
    let d = vec2f(p) + 0.5 - vec2f(u.left, u.top);
    return select(d, -d, (vec2u(u.flags) & vec2u(4, 8)) != vec2u(0));
}

fn axis_quotient(n: vec2u, d: vec2u) -> vec2u {
    let estimate = vec2u(vec2f(n) / vec2f(d));
    let lower = estimate - select(vec2u(0), vec2u(1), estimate * d > n);
    return lower + select(vec2u(0), vec2u(1), n - lower * d >= d);
}

fn fixed_axis(pos: vec2u, src: vec2u, dst: vec2u) -> vec2u {
    let n = (pos * 2u + 1u) * src;
    let whole = axis_quotient(n, dst);
    let q = whole * 32768u + axis_quotient((n - whole * dst) * 32768u, dst);
    return min(max(q, vec2u(32768)) - 32768u, (src - 1u) * 65536u);
}

fn bilinear16(a: vec4u, b: vec4u, c: vec4u, d: vec4u, f: vec2u) -> vec4u {
    let top = a * (65536u - f.x) + b * f.x;
    let bottom = c * (65536u - f.x) + d * f.x;
    let lo = (top & vec4u(65535)) * (65536u - f.y) + (bottom & vec4u(65535)) * f.y;
    let hi = (top >> vec4u(16)) * (65536u - f.y) + (bottom >> vec4u(16)) * f.y;
    return (hi + (lo >> vec4u(16)) + 32768u) >> vec4u(16);
}

fn sample_image(tex: texture_2d<f32>, pos: vec2f, size: vec2u, cropped: bool) -> vec4u {
    let dest = vec2f(u.dest_w, u.dest_h);
    let extent = vec2u(max(abs(dest), vec2f(1)));
    let linear = (u.flags & 16u) != 0u;
    let integral = (u.flags & 512u) != 0u && !cropped;
    let limit = size - 1u;
    var base: vec2i;
    var end = vec2i(limit);
    var f = vec2f(0);
    var fixed = vec2u(0);
    if (integral) {
        let xy = vec2u(max(pos, vec2f(0)));
        if (all(size == extent)) {
            return rgba(textureLoad(tex, vec2i(min(xy, limit)), 0));
        }
        if (!linear) {
            let nearest = axis_quotient((2u * xy + 1u) * size, 2u * extent);
            return rgba(textureLoad(tex, vec2i(min(nearest, limit)), 0));
        }
        let coord = fixed_axis(xy, size, extent);
        base = vec2i(coord >> vec2u(16));
        fixed = coord & vec2u(65535);
    } else {
        var coord = pos * vec2f(size) / dest;
        var low = vec2f(0);
        var high = vec2f(limit);
        if (cropped) {
            let uv_start = vec2f(u.uv0, u.uv1);
            let uv_end = vec2f(u.uv2, u.uv3);
            coord = (uv_start + pos / dest * (uv_end - uv_start)) * vec2f(size);
            low = min(uv_start, uv_end) * vec2f(size);
            high = max(uv_start, uv_end) * vec2f(size) - 1.0;
            end = min(end, vec2i(high));
        } else if (any(dest <= vec2f(0))) {
            return vec4u(0);
        }
        if (!linear) {
            return rgba(textureLoad(tex, vec2i(clamp(floor(coord), low, high)), 0));
        }
        let uv = clamp(coord - 0.5, low, high);
        base = vec2i(floor(uv));
        f = fract(uv);
    }
    let next = min(base + 1, end);
    let a = rgba(textureLoad(tex, base, 0));
    let b = rgba(textureLoad(tex, vec2i(next.x, base.y), 0));
    let c = rgba(textureLoad(tex, vec2i(base.x, next.y), 0));
    let d = rgba(textureLoad(tex, next, 0));
    if (integral) { return bilinear16(a, b, c, d, fixed); }
    let w = vec4f(1.0 - f.x, f.x, 1.0 - f.x, f.x) * vec4f(1.0 - f.y, 1.0 - f.y, f.y, f.y);
    let sum = vec4f(a) * w.x + vec4f(b) * w.y + vec4f(c) * w.z + vec4f(d) * w.w;
    return vec4u(floor(sum + 0.5));
}

fn source(p: vec2i) -> vec4u {
    let uv = vec4f(u.uv0, u.uv1, u.uv2 - 1.0, u.uv3 - 1.0);
    return sample_image(src_tex, local_position(p), vec2u(u.src_tex_w, u.src_tex_h), any(abs(uv) >= vec4f(1e-6)));
}

fn mask(p: vec2i) -> vec4u {
    let pos = local_position(p);
    let flip = (vec2u(u.flags) & vec2u(64, 128)) != vec2u(0);
    let xy = select(pos, vec2f(u.dest_w, u.dest_h) - pos, flip);
    let m = sample_image(mask_tex, xy, vec2u(u.mask_tex_w, u.mask_tex_h), false);
    return select(m, vec4u(vec3u(255) - m.rgb, m.a), (u.flags & 32u) != 0u);
}
