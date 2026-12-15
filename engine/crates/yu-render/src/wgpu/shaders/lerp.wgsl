// CGACT[TRANSITION] 的 0.474 四通道整数内核。
// k=SET+1；k<128 从 A 向 B，k=128 的配对像素使用 pavgb 向上平均，k>128 从 B 反向加权。
// 奇数宽末像素走标量尾路径；两源按相同整数坐标取样，from 越界为零，输出画布采用 ID3 目标的尺寸。

struct Lerp {
    // 权重 k = SET + 1,范围 1..=256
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
    // 全屏三角形:覆盖 [-1,1]² 的裁剪空间。
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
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
    let to_dim = vec2<i32>(textureDimensions(t_to));
    let from_dim = vec2<i32>(textureDimensions(t_from));
    let p = vec2<i32>(floor(frag.xy));

    var to_c = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    if (p.x >= 0 && p.y >= 0 && p.x < to_dim.x && p.y < to_dim.y) {
        to_c = textureLoad(t_to, p, 0);
    }
    var from_c = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    if (p.x >= 0 && p.y >= 0 && p.x < from_dim.x && p.y < from_dim.y) {
        from_c = textureLoad(t_from, p, 0);
    }

    let a = round(from_c * 255.0);
    let b = round(to_c * 255.0);
    let output_width = i32(u.output_width);
    let scalar_tail = output_width % 2 == 1 && p.x == output_width - 1;
    return transition_pixel(a, b, i32(u.f), scalar_tail);
}
