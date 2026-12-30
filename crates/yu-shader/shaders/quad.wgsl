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

@vertex
fn vs_main(in: VsIn) -> VsOut {
    return VsOut(vec4<f32>(in.position, 0.0, 1.0), in.uv, in.alpha);
}

@group(0) @binding(0) var src_texture: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(src_texture, src_sampler, in.uv);
    let w_layer = clamp(in.alpha, 0.0, 1.0);
    let w_pa = min((texel.a * 255.0 + 1.0) * (1.0 / 256.0) * w_layer, 1.0);
    if (SRC_MODE == 0u) {
        return vec4<f32>(texel.rgb, w_layer);
    }
    if (SRC_MODE == 1u) {
        return vec4<f32>(texel.rgb, w_pa);
    }
    if (SRC_MODE == 2u) {
        let s_eff = min(texel.rgb * (w_pa + 1.0 / 255.0), vec3<f32>(1.0));
        return vec4<f32>(s_eff, w_pa);
    }
    if (SRC_MODE == 3u) {
        return vec4<f32>(max(texel.rgb - (1.0 - w_layer), vec3<f32>(0.0)), w_layer);
    }
    if (SRC_MODE == 4u) {
        return vec4<f32>(max(texel.rgb - (1.0 - w_pa), vec3<f32>(0.0)), w_pa);
    }
    if (SRC_MODE == 5u) {
        return vec4<f32>(texel.rgb * w_layer + (1.0 - w_layer), 1.0);
    }
    if (SRC_MODE == 6u) {
        return vec4<f32>(texel.rgb * w_layer, w_layer);
    }
    if (SRC_MODE == 7u) {
        return vec4<f32>(texel.rgb * w_pa, w_pa);
    }
    if (SRC_MODE == 8u) {
        return vec4<f32>(texel.rgb * w_layer, w_layer);
    }
    if (SRC_MODE == 9u) {
        return vec4<f32>(texel.rgb * w_pa, w_pa);
    }
    if (SRC_MODE == 10u) {
        return vec4<f32>(vec3<f32>(1.0) - (vec3<f32>(1.0) - texel.rgb) * w_layer, w_layer);
    }
    if (SRC_MODE == 11u) {
        return vec4<f32>(vec3<f32>(1.0) - (vec3<f32>(1.0) - texel.rgb) * w_pa, w_pa);
    }
    if (SRC_MODE == 13u) {
        return vec4<f32>(texel.rgb, texel.a * w_layer);
    }
    if (SRC_MODE == 14u) {
        return texel;
    }
    return vec4<f32>(texel.rgb * w_pa + (1.0 - w_pa), 1.0);
}
