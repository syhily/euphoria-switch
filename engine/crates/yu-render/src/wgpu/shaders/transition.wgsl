// CGACT TRANSITION/TRANSITION2 的落点 GPU 内核。
// 无 X/Y 的 TRANSITION 使用 lerp.wgsl；这里只处理带落点的两源混合及 TRANSITION2。
// 矩形外保留 base，源坐标越界按零处理。

struct Params {
    // 0 = TRANSITION,1 = TRANSITION2
    mode: u32,
    dx: i32,
    dy: i32,
    progress: i32,
    contrast: i32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var t_base: texture_2d<f32>;
@group(0) @binding(1) var t_from: texture_2d<f32>;
@group(0) @binding(2) var t_to: texture_2d<f32>;
// TRANSITION2 的 ID3;mode 0 时绑定 `to` 作占位,不读取。
@group(0) @binding(3) var t_mask: texture_2d<f32>;
@group(0) @binding(4) var<uniform> u: Params;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}

fn load_or_zero(t: texture_2d<f32>, p: vec2<i32>) -> vec4<f32> {
    let d = vec2<i32>(textureDimensions(t));
    if (p.x < 0 || p.y < 0 || p.x >= d.x || p.y >= d.y) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return textureLoad(t, p, 0);
}

fn transition_pixel(a: vec4<f32>, b: vec4<f32>, weight: i32, scalar_tail: bool) -> vec4<f32> {
    var out = vec4<i32>();
    for (var c = 0u; c < 4u; c++) {
        let av = i32(a[c]);
        let bv = i32(b[c]);
        out[c] = select(
            av + (((bv - av) * weight) >> 8),
            bv + (((av - bv) * (256 - weight)) >> 8),
            weight > 128,
        );
        if (weight == 128 && !scalar_tail) {
            out[c] = (av + bv + 1) >> 1;
        }
    }
    return vec4<f32>(out) / 255.0;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(frag.xy));
    let base = textureLoad(t_base, p, 0);
    let from_dim = vec2<i32>(textureDimensions(t_from));
    let sp = p - vec2<i32>(u.dx, u.dy);
    // 落点/源矩形外:官方不写目标。
    if (sp.x < 0 || sp.y < 0 || sp.x >= from_dim.x || sp.y >= from_dim.y) {
        return base;
    }

    if (u.mode == 0u) {
        let a = round(textureLoad(t_from, sp, 0) * 255.0);
        let b = round(load_or_zero(t_to, sp) * 255.0);
        let base_dim = vec2<i32>(textureDimensions(t_base));
        let x_start = max(u.dx, 0);
        let x_end = min(u.dx + from_dim.x, base_dim.x);
        let rect_width = x_end - x_start;
        let scalar_tail = rect_width % 2 == 1 && p.x == x_end - 1;
        return transition_pixel(a, b, clamp(u.progress, 0, 255) + 1, scalar_tail);
    }

    // TRANSITION2 端点:原样拷贝(含 alpha)。
    if (u.progress <= 0) {
        return textureLoad(t_from, sp, 0);
    }
    if (u.progress >= 255) {
        return load_or_zero(t_to, sp);
    }

    let from_c = vec4<u32>(round(textureLoad(t_from, sp, 0) * 255.0));
    let to_c = vec4<u32>(round(load_or_zero(t_to, sp) * 255.0));
    let mask = vec4<u32>(round(load_or_zero(t_mask, sp) * 255.0));
    let m = i32(mask.z);
    let progress = u.progress; // 1..254
    let k = 256 - progress;
    let s2 = clamp(u.contrast, 0, 256);
    var w: i32;
    if (s2 == 256) {
        w = select(0, 256, m >= progress);
    } else {
        let acc = m * s2;
        var v = (acc >> 1) + ((s2 >> 1) * k) + (s2 * -128) + k;
        v = min(v, 255);
        w = v + 1;
    }
    if (w < 2) {
        return vec4<f32>(vec4<f32>(to_c) / 255.0);
    }
    var out: vec4<u32>;
    for (var c = 0u; c < 4u; c += 1u) {
        let d = i32(to_c[c]) - (((i32(to_c[c]) - i32(from_c[c])) * w) >> 8);
        out[c] = bitcast<u32>(d) & 0xFFu;
    }
    return vec4<f32>(vec4<f32>(out) / 255.0);
}
