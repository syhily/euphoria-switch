struct Params {

    x0: i32,
    y0: i32,
    cw: i32,
    ch: i32,
    dst_w: u32,
    dst_h: u32,
    bilinear: u32,
    profile: u32,
    map_mode: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: Params;
@group(0) @binding(2) var<storage, read> map_axes: array<vec2<i32>>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}

fn texel(p: vec2<i32>) -> vec4<f32> {
    let d = vec2<i32>(textureDimensions(t_src));
    if (p.x < 0 || p.y < 0 || p.x >= d.x || p.y >= d.y) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return vec4<f32>(round(textureLoad(t_src, p, 0) * 255.0));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(frag.xy));
    let dw = max(1, i32(u.dst_w));
    let dh = max(1, i32(u.dst_h));
    if (u.map_mode == 1u) {
        let mx = map_axes[u32(p.x)];
        let my = map_axes[u.dst_w + u32(p.y)];
        return texel(vec2<i32>(mx.x, my.x)) / 255.0;
    }
    if (u.map_mode == 2u) {
        let mx = map_axes[u32(p.x)];
        let my = map_axes[u.dst_w + u32(p.y)];
        let ix = mx.x;
        let iy = my.x;
        let f = u32(mx.y);
        let g = u32(my.y);
        let a = vec4<u32>(texel(vec2<i32>(ix, iy)));
        let b = vec4<u32>(texel(vec2<i32>(ix + 1, iy)));
        let c = vec4<u32>(texel(vec2<i32>(ix, iy + 1)));
        let d = vec4<u32>(texel(vec2<i32>(ix + 1, iy + 1)));
        var out = vec4<u32>();
        for (var channel = 0u; channel < 4u; channel = channel + 1u) {
            let top = a[channel] * (256u - f) + b[channel] * f;
            let bottom = c[channel] * (256u - f) + d[channel] * f;
            if (u.profile == 1u) {
                let h0 = top / 256u;
                let h1 = bottom / 256u;
                out[channel] = (h0 * (256u - g) + h1 * g) / 256u;
            } else {
                out[channel] = top * (256u - g) / 65536u + bottom * g / 65536u;
            }
        }
        return vec4<f32>(out) / 255.0;
    }
    if (u.bilinear == 0u) {
        let sx = u.x0 + p.x * u.cw / dw;
        let sy = u.y0 + p.y * u.ch / dh;
        return texel(vec2<i32>(sx, sy)) / 255.0;
    }
    let x1 = u.x0 + u.cw - 1;
    let y1 = u.y0 + u.ch - 1;
    let rx = (x1 - u.x0) * 100;
    let ry = (y1 - u.y0) * 100;
    let dw2 = i32(u.dst_w) * 100;
    let dh2 = i32(u.dst_h) * 100;
    let denx = select(dw2 - 100, 100, dw2 == 100);
    let deny = select(dh2 - 100, 100, dh2 == 100);
    let f0x = (u.x0 * 100 % 100) * 256 / 100;
    let f0y = (u.y0 * 100 % 100) * 256 / 100;
    let ax = select(f0x, 0, dw2 >= rx);
    let bx = select(0, f0x, dw2 >= rx);
    let ay = select(f0y, 0, dh2 >= ry);
    let by = select(0, f0y, dh2 >= ry);
    let mapx = rx * (p.x * 256 + ax) / denx + bx;
    let mapy = ry * (p.y * 256 + ay) / deny + by;
    let ix = u.x0 + (mapx >> 8);
    let iy = u.y0 + (mapy >> 8);
    let fx = mapx & 255;
    let fy = mapy & 255;
    let p00 = texel(vec2<i32>(ix, iy));
    let p10 = texel(vec2<i32>(ix, iy + 1));
    let p01 = texel(vec2<i32>(ix + 1, iy));
    let p11 = texel(vec2<i32>(ix + 1, iy + 1));
    let a = vec4<u32>(round(p00 * 255.0));
    let b = vec4<u32>(round(p01 * 255.0));
    let c = vec4<u32>(round(p10 * 255.0));
    let d = vec4<u32>(round(p11 * 255.0));
    let f = u32(fx);
    let g = u32(fy);
    var out = vec4<u32>();
    for (var channel = 0u; channel < 4u; channel = channel + 1u) {
        let top = a[channel] * (256 - f) + b[channel] * f;
        let bottom = c[channel] * (256 - f) + d[channel] * f;
        if (u.profile == 1u) {
            let h0 = top / 256;
            let h1 = bottom / 256;
            out[channel] = (h0 * (256 - g) + h1 * g) / 256;
        } else {
            out[channel] = top * (256 - g) / 65536 + bottom * g / 65536;
        }
    }
    return vec4<f32>(out) / 255.0;
}
