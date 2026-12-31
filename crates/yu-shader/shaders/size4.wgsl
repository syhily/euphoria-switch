struct Params {
    mode: u32,
    ratio: i32,
    left: i32,
    top: i32,

    dst_w: i32,
    dst_h: i32,
    region_w: i32,
    region_h: i32,
};

@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}

fn dims() -> vec2<i32> {
    return vec2<i32>(textureDimensions(t_src));
}

fn load(p: vec2<i32>) -> vec4<i32> {
    let d = dims();
    if (p.x < 0 || p.y < 0 || p.x >= d.x || p.y >= d.y) {
        return vec4<i32>(0, 0, 0, 0);
    }
    return vec4<i32>(round(textureLoad(t_src, p, 0) * 255.0));
}

fn pack(px: vec4<i32>) -> vec4<f32> {
    return vec4<f32>(f32(px.x) / 255.0, f32(px.y) / 255.0, f32(px.z) / 255.0, f32(px.w) / 255.0);
}

fn wrap16(v: i32) -> i32 {
    return (v << 16u) >> 16u;
}

fn supersample_map(k: i32, out: i32, span: i32) -> i32 {
    return ((k * 65536 / (2 * out)) * span) >> 8u;
}

fn supersample(x: i32, y: i32) -> vec4<i32> {
    let ix = u.left + (x >> 8u);
    let fx = x & 255;
    let iy = u.top + (y >> 8u);
    let fy = y & 255;
    let p00 = load(vec2<i32>(ix, iy));
    let p01 = load(vec2<i32>(ix + 1, iy));
    let p10 = load(vec2<i32>(ix, iy + 1));
    let p11 = load(vec2<i32>(ix + 1, iy + 1));
    let h0 = p00 + (((p01 - p00) * fx) >> vec4<u32>(8u));
    let h1 = p10 + (((p11 - p10) * fx) >> vec4<u32>(8u));
    return (h0 + (((h1 - h0) * fy) >> vec4<u32>(8u))) & vec4<i32>(255);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(frag.xy));
    if (p.x < 0 || p.y < 0 || p.x >= u.dst_w || p.y >= u.dst_h) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    if (u.mode == 2u) {
        if (u.dst_w < 2 || u.dst_h < 2 || p.y >= u.dst_h - 2 || p.x >= u.dst_w - 1) {
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
        let s00 = supersample(supersample_map(2 * p.x, u.dst_w, u.region_w), supersample_map(2 * p.y, u.dst_h, u.region_h));
        let s01 = supersample(supersample_map(2 * p.x + 1, u.dst_w, u.region_w), supersample_map(2 * p.y, u.dst_h, u.region_h));
        let s10 = supersample(supersample_map(2 * p.x, u.dst_w, u.region_w), supersample_map(2 * p.y + 1, u.dst_h, u.region_h));
        let s11 = supersample(supersample_map(2 * p.x + 1, u.dst_w, u.region_w), supersample_map(2 * p.y + 1, u.dst_h, u.region_h));
        return pack((s00 + s01 + s10 + s11) >> vec4<u32>(2u));
    }

    let sx = u.left + p.x * u.ratio;
    let sy = u.top + p.y * u.ratio;
    if (u.mode == 1u) {
        let p00 = load(vec2<i32>(sx, sy));
        let p10 = load(vec2<i32>(sx, sy + 1));
        let p01 = load(vec2<i32>(sx + 1, sy));
        let p11 = load(vec2<i32>(sx + 1, sy + 1));
        return pack((((p00 + p10 + 1) >> vec4<u32>(1u)) + ((p01 + p11 + 1) >> vec4<u32>(1u)) + 1) >> vec4<u32>(1u));
    }

    if (u.ratio == 1) {
        return pack(load(vec2<i32>(sx, sy)));
    }
    let count = u.ratio * u.ratio;
    var sums = vec4<i32>(0, 0, 0, 0);
    for (var r = 0; r < u.ratio; r = r + 1) {
        for (var column = 0; column < u.ratio; column = column + 1) {
            sums = sums + load(vec2<i32>(sx + column, sy + r));
        }
    }
    return pack(vec4<i32>(wrap16(sums.x) / count, wrap16(sums.y) / count, wrap16(sums.z) / count, wrap16(sums.w) / count));
}
