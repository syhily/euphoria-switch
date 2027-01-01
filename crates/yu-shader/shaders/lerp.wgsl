struct Lerp {

    f: u32,
    output_width: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var t_from: texture_2d<f32>;
@group(0) @binding(1) var t_to: texture_2d<f32>;
@group(0) @binding(2) var<uniform> u: Lerp;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {

    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}

fn transition_pixel(a: vec4<i32>, b: vec4<i32>, weight: i32, scalar_tail: bool) -> vec4<i32> {
    var out = vec4<i32>();
    for (var c = 0u; c < 4u; c++) {
        let av = a[c];
        let bv = b[c];
        var value: i32;
        if (scalar_tail || weight < 128) {
            value = av + (((bv - av) * weight) >> 8);
        } else if (weight == 128) {
            value = (av + bv + 1) >> 1;
        } else {
            value = bv + (((av - bv) * (256 - weight)) >> 8);
        }
        out[c] = clamp(value, 0, 255);
    }
    return out;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(frag.xy));
    let ww = i32(u.output_width);
    let from_dim = vec2<i32>(textureDimensions(t_from));
    let to_dim = vec2<i32>(textureDimensions(t_to));
    let to_len = to_dim.x * to_dim.y;
    var color = vec4<i32>(0, 0, 0, 0);
    if ((p.y + 1) * ww <= to_len) {
        let to_index = p.y * ww + p.x;
        let to_px = textureLoad(t_to, vec2<i32>(to_index % to_dim.x, to_index / to_dim.x), 0);
        let overlap = min(from_dim.x, ww);
        var from_px = vec4<f32>(0.0, 0.0, 0.0, 0.0);
        if (p.y < from_dim.y && p.x < overlap) {
            from_px = textureLoad(t_from, p, 0);
        }
        let scalar_tail = (ww % 2 == 1) && p.x == ww - 1;
        color = transition_pixel(
            vec4<i32>(round(from_px * 255.0)),
            vec4<i32>(round(to_px * 255.0)),
            i32(u.f),
            scalar_tail,
        );
    }
    return vec4<f32>(color) / 255.0;
}
