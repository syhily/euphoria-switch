struct Params {
    mode: u32,

    src_layer_alpha: u32,

    dst_layer_alpha: u32,

    dx: i32,
    dy: i32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var t_lower: texture_2d<f32>;
@group(0) @binding(1) var t_upper: texture_2d<f32>;
@group(0) @binding(2) var<uniform> u: Params;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let lower_dim = vec2<i32>(textureDimensions(t_lower));
    let upper_dim = vec2<i32>(textureDimensions(t_upper));
    let p = vec2<i32>(floor(frag.xy));

    var lower = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    if (p.x >= 0 && p.y >= 0 && p.x < lower_dim.x && p.y < lower_dim.y) {
        lower = textureLoad(t_lower, p, 0);
    }

    let pu = p - vec2<i32>(u.dx, u.dy);
    if (pu.x < 0 || pu.y < 0 || pu.x >= upper_dim.x || pu.y >= upper_dim.y) {
        return lower;
    }
    let upper = textureLoad(t_upper, pu, 0);
    let l_raw = vec4<u32>(round(lower * 255.0));
    let up_raw = vec4<u32>(round(upper * 255.0));

    if (u.mode == 1u) {
        return vec4<f32>(
            f32(l_raw.x ^ up_raw.x) / 255.0,
            f32(l_raw.y ^ up_raw.y) / 255.0,
            f32(l_raw.z ^ up_raw.z) / 255.0,
            lower.a,
        );
    }
    if (u.mode == 2u) {
        return vec4<f32>(
            f32(l_raw.x & up_raw.x) / 255.0,
            f32(l_raw.y & up_raw.y) / 255.0,
            f32(l_raw.z & up_raw.z) / 255.0,
            lower.a,
        );
    }

    if (u.mode == 3u) {
        return vec4<f32>(lower.rgb, upper.b);
    }

    let la = l_raw.w;
    let ua = up_raw.w;
    let p3 = i32(u.dst_layer_alpha);
    let p4 = i32(u.src_layer_alpha);

    let a1 = (i32(la) * p3) >> 8;
    var a_out = 0u;
    var rgb = vec3<u32>(0u, 0u, 0u);
    if (p4 == 256) {
        let t = u32(a1) * ua / 255u;
        a_out = u32((a1 + i32(ua) - i32(t)) & 255);
        var weight = 0u;
        if (a_out != 0u) {
            weight = ua * 256u / a_out;
        }
        for (var c = 0u; c < 3u; c += 1u) {
            let delta = i32(up_raw[c]) - i32(l_raw[c]);
            let v = i32(l_raw[c]) + ((delta * i32(weight)) >> 8);
            rgb[c] = u32(v & 255);
        }
    } else {
        let t = ((i32(ua) + 1) * a1) >> 8;
        let w = ((i32(ua) - t) * p4) >> 8;
        a_out = u32((a1 + w) & 255);
        let den = i32(a_out) + 1;
        for (var c = 0u; c < 3u; c += 1u) {
            let delta = ((i32(up_raw[c]) - i32(l_raw[c])) * p4) >> 8;
            let v = i32(l_raw[c]) + delta * i32(ua) / den;
            rgb[c] = u32(v & 255);
        }
    }
    return vec4<f32>(
        f32(rgb.x) / 255.0,
        f32(rgb.y) / 255.0,
        f32(rgb.z) / 255.0,
        f32(a_out) / 255.0,
    );
}
