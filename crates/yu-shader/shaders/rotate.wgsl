struct Params {
    mode: u32,
    lt180: u32,
    w: i32,
    h: i32,

    s: i32,
    c: i32,
    base_x: i32,
    base_y: i32,

    p0x: i32,
    p0y: i32,
    p1x: i32,
    p1y: i32,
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
        return vec4<i32>(0xcc, 0xcc, 0xcc, 0xcc);
    }
    return vec4<i32>(round(textureLoad(t_src, p, 0) * 255.0));
}

fn pack(px: vec4<i32>) -> vec4<f32> {
    return vec4<f32>(f32(px.x) / 255.0, f32(px.y) / 255.0, f32(px.z) / 255.0, f32(px.w) / 255.0);
}

fn span(px: i32, py: i32) -> vec4<i32> {
    let a = px + 1 + ((u.h - py) * (-u.s)) / u.c;
    let b = px + 1 + ((-py * u.c + u.h * u.c) / u.s);
    let e = px + 2 + ((u.h - py) * (-u.s)) / u.c;
    let eb = px + 2 + ((-py * u.c + u.h * u.c) / u.s);
    return vec4<i32>(a, b, e, eb);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(frag.xy));
    if (p.x < 0 || p.y < 0 || p.x >= u.w || p.y >= u.h) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    if (u.mode == 1u) {
        return pack(load(p));
    }
    if (u.mode == 2u) {
        return pack(load(vec2<i32>(u.w - 1 - p.x, u.h - 1 - p.y)));
    }
    var start = u.w / 2 - u.h / 2;
    var end = u.w / 2 + u.h / 2;
    if (u.mode == 0u) {
        let a = span(u.p0x, u.p0y + p.y);
        let b = span(u.p1x, u.p1y + p.y);
        if (u.lt180 == 1u) {
            start = max(a.z, b.w);
            end = min(a.y, b.x);
        } else {
            start = max(a.w, b.z);
            end = min(a.x, b.y);
        }
    }
    start = max(start, 0);
    end = min(end, u.w - 1);
    if (p.x < start || p.x >= end) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    let base_x = u.base_x - u.s * p.y;
    let base_y = u.base_y + u.c * p.y;
    let sx = (base_x + u.c * p.x) >> 16u;
    let sy = (base_y + u.s * p.x) >> 16u;
    return pack(load(vec2<i32>(sx, sy)));
}
