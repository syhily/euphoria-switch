// `CGACT[MERGE2/XOR/AND]` 的 GPU 合成(整面,读 lower+upper 写新表面)。
//
// 三者都只在两图按落点 `(dx,dy)` 贴入后的**求交区**改像素,其余像素按
// lower 原样返回(CPU 参考实现 `apply_bitwise_at`/`apply_merge_at_layers`
// 用求交矩形作循环上界)。
//
// - `MODE=1` XOR / `MODE=2` AND:RGB 位运算,alpha 不变。
// - `MODE=0` MERGE2 —— 下面详述。
//
// YU-RIS 0.474 MERGE2 selects 0x402444 when S=256 and 0x402340 otherwise.
// S=256 pre-scales destination alpha by D, then uses the MERGE core color tail.
// The dual-alpha path divides by Aout+1 with truncation toward zero.
// Every output channel keeps its low byte.

struct Params {
    mode: u32,
    // 上层的 `[层+0x80]`(0..256)。MERGE2 里作为 srcA = 源混合强度。
    src_layer_alpha: u32,
    // 下层的 `[层+0x80]`(0..256)。MERGE2 里作为 dstA,乘进下层像素 alpha。
    dst_layer_alpha: u32,
    // `CGACT[X=… Y=…]` 的落点:上层左上角在下层表面上的坐标。
    // 官方同族 6 个执行体(含 `0x43b33c`/`0x43b8ec`)都把它交给
    // `FUN_0043b518` 做四边裁剪(DIV-GFX-086)。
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
    // 上层按落点 `(dx,dy)` 贴入:目标像素 p 取上层 `p-(dx,dy)`;越界部分
    // 原样返回下层(与 CPU 参考实现 `apply_bitwise_at`/`apply_merge_at_layers`
    // 的求交上界一致)。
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
    // `CG[MID]`:REA `0x42a862..0x42a88c` — 两层宽高相等时
    // `target.a = mask.b` (BGRA byte 0 in 0.474 CG[MID], RGB preserved).
    if (u.mode == 3u) {
        return vec4<f32>(lower.rgb, upper.b);
    }

    // ---- MERGE2 ----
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
