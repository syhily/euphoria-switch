// 普通图层 quad。
//
// SRC_MODE(管线常量,按 0.474 CPU 合成器 `0x421911` 的线性有效 alpha `a = tex_a * layer_a` 映射):
//   0 = MODE 0/1 (Normal/Add): 源色 T, 由硬件 SrcAlpha 乘以片元 alpha
//   1 = MODE 2/5/6/9 (Subtract/Screen/Lighten/Exclusion): T * a
//       (Screen: dst + (1 - dst)*(T*a) = lerp(dst, screen(dst, T), a);
//        Exclusion: dst + T*a - 2*dst*T*a = lerp(dst, excl(dst, T), a))
//   2 = MODE 3/7 (Multiply/Darken): T * a + (1 - a)
//       (Multiply: dst * (T*a + 1 - a) = lerp(dst, dst*T, a))
//   3 = Normal 逐像素 alpha: 按目标行对齐区分 MMX/标量，预乘源色后由固定管线合成；
//       alpha 的整数部分携带目标宽度，小数部分是层 alpha。
//
// alpha 链与软后端逐位一致:texel8 = round(a*255),
// src8 = round(texel8*layer8/255)。SRC_MODE=0 时 RGB 保持未量化的采样值,
// 以维持既有 600 帧基线(线性过滤边缘不被额外量化)。

struct VsIn {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) alpha: f32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
};

override SRC_MODE: u32 = 0u;
/// 1 = 子组 RT:官方 RT alpha 不参与父级合成(EVID-J-08),采样时按不透明。
override OPAQUE_TEX: u32 = 0u;

@vertex
fn vs_main(in: VsIn) -> VsOut {
    return VsOut(vec4<f32>(in.position, 0.0, 1.0), in.uv, in.alpha);
}

@group(0) @binding(0) var src_texture: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(src_texture, src_sampler, in.uv);
    let texel_a = select(texel.a, 1.0, OPAQUE_TEX == 1u);
    let layer_alpha = select(in.alpha, fract(in.alpha), SRC_MODE == 3u);
    let layer8 = round(layer_alpha * 255.0);
    let texel8 = round(texel_a * 255.0);
    let src8 = round(texel8 * layer8 / 255.0);
    let frag = src8 / 255.0;
    if (SRC_MODE == 0u) {
        return vec4<f32>(texel.rgb, frag);
    }
    if (SRC_MODE == 3u) {
        let width = u32(floor(in.alpha));
        let x = u32(in.clip.x);
        let y = u32(in.clip.y);
        let scalar = width % 2u == 1u
            && ((y % 2u == 1u && x == 0u) || (y % 2u == 0u && x == width - 1u));
        let sa = u32(texel8);
        if (scalar) {
            let eff = select(((sa * u32(layer8)) >> 8u & 0xffu) + 1u, sa + 1u, layer8 == 255.0);
            return vec4<f32>(texel.rgb * (f32(eff) / 256.0), f32(eff) / 256.0);
        }
        if (layer8 == 255.0) {
            let factor = (sa << 8u) | u32(round(texel.r * 255.0));
            return vec4<f32>(
                floor(texel.rgb * 255.0 * (f32(factor) / 65536.0)) / 255.0,
                f32(sa + 1u) / 256.0,
            );
        }
        let eff = (u32(layer8) * sa) >> 8u;
        return vec4<f32>(
            floor(texel.rgb * 255.0 * (f32(eff) / 256.0)) / 255.0,
            f32(eff) / 256.0,
        );
    }
    var stage8 = texel.rgb;
    if (SRC_MODE == 1u) {
        stage8 = round(texel.rgb * src8);
    } else {
        stage8 = round(texel.rgb * src8 + (1.0 - frag) * 255.0);
    }
    return vec4<f32>(stage8 / 255.0, frag);
}
