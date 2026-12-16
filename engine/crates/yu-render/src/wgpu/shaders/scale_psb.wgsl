struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VsOut {
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
    );
    let position = positions[index];
    var out: VsOut;
    out.clip = vec4<f32>(position, 0.0, 1.0);
    out.uv = vec2<f32>((position.x + 1.0) * 0.5, (1.0 - position.y) * 0.5);
    return out;
}

@group(0) @binding(0) var src_texture: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
struct Scale {
    tex_size: vec2<f32>,
    sharp_n: vec2<f32>,
};
@group(0) @binding(2) var<uniform> scale: Scale;

fn texel_at(x: i32, y: i32) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(src_texture));
    let clamped = clamp(vec2<i32>(x, y), vec2<i32>(0), size - vec2<i32>(1));
    return textureLoad(src_texture, clamped, 0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {

    let base = in.uv - 0.5 / scale.tex_size;
    let position = base * scale.tex_size;

    let origin = floor(position);
    let f = position - origin;
    let ix = i32(origin.x);
    let iy = i32(origin.y);
    let w = clamp(
        (f - vec2<f32>(0.5)) * scale.sharp_n + vec2<f32>(0.5),
        vec2<f32>(0.0),
        vec2<f32>(1.0),
    );
    let t0 = texel_at(ix, iy);
    let t1 = texel_at(ix + 1, iy);
    let t2 = texel_at(ix, iy + 1);
    let t3 = texel_at(ix + 1, iy + 1);
    let top = mix(t0, t1, w.x);
    let bottom = mix(t2, t3, w.x);
    return clamp(mix(top, bottom, w.y), vec4<f32>(0.0), vec4<f32>(1.0));
}
