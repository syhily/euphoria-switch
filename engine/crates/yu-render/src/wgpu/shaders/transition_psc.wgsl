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

@vertex
fn vs_main(in: VsIn) -> VsOut {
    return VsOut(vec4<f32>(in.position, 0.0, 1.0), in.uv, in.alpha);
}

@group(0) @binding(0) var src_texture: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var mask_texture: texture_2d<f32>;
@group(0) @binding(3) var mask_sampler: sampler;
struct Fade {
    fade: f32,
    fade2: f32,
    alpha: f32,
    pad: f32,

    src_min: vec2<f32>,
    src_max: vec2<f32>,

    mask_min: vec2<f32>,
    mask_max: vec2<f32>,
};
@group(0) @binding(4) var<uniform> fade: Fade;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {

    let span = fade.src_max - fade.src_min;
    let safe = select(vec2<f32>(1e-6, 1e-6), span, abs(span) > vec2<f32>(1e-6, 1e-6));
    let unit = clamp((in.uv - fade.src_min) / safe, vec2<f32>(0.0), vec2<f32>(1.0));
    var mask_uv = fade.mask_min + unit * (fade.mask_max - fade.mask_min);

    let mask_flags = i32(fade.pad);
    if (mask_flags & 2) != 0 {
        mask_uv.x = fade.mask_min.x + fade.mask_max.x - mask_uv.x;
    }
    if (mask_flags & 4) != 0 {
        mask_uv.y = fade.mask_min.y + fade.mask_max.y - mask_uv.y;
    }
    let texel = textureSample(src_texture, src_sampler, in.uv);
    let mask = textureSample(mask_texture, mask_sampler, mask_uv);
    let mask_texel = select(mask.b, 1.0 - mask.b, (mask_flags & 1) != 0);
    let m = i32(round(mask_texel * 255.0));
    let t = clamp(i32(round(fade.fade)), 0, 256);
    let ta = clamp(i32(round(fade.fade2)), 0, 256);
    let la = clamp(i32(round(fade.alpha * 256.0)), 0, 256);
    var raw = 0;
    if (t <= 0 || la <= 0) {
        raw = 0;
    } else if (t >= 256) {
        raw = 256;
    } else if (ta >= 256) {
        raw = select(0, 256, m >= 256 - t);
    } else {
        let v = ((m * ta) >> 1u) + (ta >> 1u) * t - 128 * ta + t;
        raw = max(min(v, 255) + 1, 0);
    }
    let eff = (raw * la) >> 8u;
    let alpha8 = select(round((f32(min(eff, 256)) / 256.0) * 255.0), 0.0, eff <= 1);
    let texel8 = round(texel.a * 255.0);
    let src8 = round(texel8 * alpha8 / 255.0);
    return vec4<f32>(texel.rgb, src8 / 255.0);
}
