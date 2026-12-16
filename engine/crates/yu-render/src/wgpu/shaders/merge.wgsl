@group(0) @binding(0) var t_lower: texture_2d<f32>;
@group(0) @binding(1) var t_upper: texture_2d<f32>;

struct MergeParams {
    src: u32,
    dst: u32,
    dx: i32,
    dy: i32,
    origin: vec2<i32>,
};
@group(0) @binding(2) var<uniform> u_merge: MergeParams;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}

fn shift_product(delta: i32, weight: i32) -> i32 {
    let negative = delta < 0;
    let magnitude = u32(select(delta, -delta, negative)) * u32(weight);
    if (negative) {
        return -i32((magnitude + 65535u) >> 16);
    }
    return i32(magnitude >> 16);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let lower_dim = vec2<i32>(textureDimensions(t_lower));
    let upper_dim = vec2<i32>(textureDimensions(t_upper));
    let p = vec2<i32>(floor(frag.xy)) + u_merge.origin;

    var lower = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    if (p.x >= 0 && p.y >= 0 && p.x < lower_dim.x && p.y < lower_dim.y) {
        lower = textureLoad(t_lower, p, 0);
    }

    let pu = p - vec2<i32>(u_merge.dx, u_merge.dy);
    if (pu.x < 0 || pu.y < 0 || pu.x >= upper_dim.x || pu.y >= upper_dim.y) {
        return lower;
    }
    let upper = textureLoad(t_upper, pu, 0);
    let up = vec4<u32>(round(upper * 255.0));
    let l_raw = vec4<u32>(round(lower * 255.0));
    let ua = up.w;
    if (ua == 0u) {

        return lower;
    }
    let la = l_raw.w;
    let layer = u_merge.src;

    let t = la * ua / 255u;
    let w = ((i32(ua) - i32(t)) * i32(layer)) >> 8;
    let a_out = u32((i32(la) + w) & 255);
    var u_w = 0u;
    if (a_out != 0u) {
        u_w = ua * 256u / a_out;
    }
    let prod = i32(u_w) * i32(layer);

    var rgb = vec3<u32>(0u, 0u, 0u);
    for (var c = 0u; c < 3u; c += 1u) {
        let delta = i32(up[c]) - i32(l_raw[c]);
        let adjustment = select(shift_product(delta, prod), (delta * i32(u_w)) >> 8, layer == 256u);
        rgb[c] = u32((i32(l_raw[c]) + adjustment) & 255);
    }
    return vec4<f32>(
        f32(rgb.x) / 255.0,
        f32(rgb.y) / 255.0,
        f32(rgb.z) / 255.0,
        f32(a_out) / 255.0,
    );
}
