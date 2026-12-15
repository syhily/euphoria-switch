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

fn coverage(mask_byte: u32, texel_alpha: u32, t: i32, ta: i32, layer_alpha: i32) -> u32 {
    if (t <= 0 || layer_alpha <= 0) {
        return 0u;
    }
    var raw = 0;
    if (t >= 256) {
        raw = 256;
    } else if (ta >= 256) {
        raw = select(0, 256, i32(mask_byte) >= 256 - t);
    } else {
        let v = ((i32(mask_byte) * ta) >> 1) + (ta >> 1) * t - 128 * ta + t;
        raw = max(min(v, 255) + 1, 0);
    }
    let eff = (raw * layer_alpha) >> 8;
    if (eff <= 1) {
        return 0u;
    }
    let alpha8 = u32(round((f32(min(eff, 256)) / 256.0) * 255.0));
    return (texel_alpha * alpha8 + 127u) / 255u;
}

fn evaluate(in: VsOut, stage: u32) -> vec4<f32> {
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
    let t = clamp(i32(round(fade.fade)), 0, 256);
    let ta = clamp(i32(round(fade.fade2)), 0, 256);
    let layer_alpha = clamp(i32(round(fade.alpha * 256.0)), 0, 256);
    let texel_alpha = u32(round(texel.a * 255.0));
    let mask8 = vec4<u32>(round(mask * 255.0));
    var covered = vec4<u32>();
    for (var c = 0u; c < 3u; c++) {
        let byte = select(mask8[c], 255u - mask8[c], (mask_flags & 1) != 0);
        covered[c] = coverage(byte, texel_alpha, t, ta, layer_alpha);
    }
    let weight = vec3<f32>(covered.xyz) / 255.0;
    if (stage == 0u) {
        return vec4<f32>(vec3<f32>(1.0) - weight, 1.0);
    }
    return vec4<f32>(texel.rgb * weight, 1.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return evaluate(in, 0u);
}

@fragment
fn fs_add(in: VsOut) -> @location(0) vec4<f32> {
    return evaluate(in, 1u);
}
