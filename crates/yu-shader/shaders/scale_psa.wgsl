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

    tex_diff_u: vec2<f32>,
};
@group(0) @binding(2) var<uniform> scale: Scale;

fn row(c0: vec4<f32>, c1: vec4<f32>, c2: vec4<f32>, c3: vec4<f32>, weights: vec4<f32>) -> vec4<f32> {
    return c1 * weights.y + c0 * weights.x + c2 * weights.z + c3 * weights.w;
}

fn tap(x: i32, y: i32) -> vec4<f32> {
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
    let ix = i32(origin.x) - 1;
    let iy = i32(origin.y) - 1;
    let f2 = f * f;
    let f3 = f2 * f;
    let wx = vec4<f32>(
        -f3.x + 2.0 * f2.x - f.x,
        f3.x - 2.0 * f2.x + 1.0,
        -f3.x + f2.x + f.x,
        f3.x - f2.x,
    );
    let wy = vec4<f32>(
        -f3.y + 2.0 * f2.y - f.y,
        f3.y - 2.0 * f2.y + 1.0,
        -f3.y + f2.y + f.y,
        f3.y - f2.y,
    );

    let r0 = row(
        tap(ix, iy),
        tap(ix + 1, iy),
        tap(ix + 2, iy),
        tap(ix + 3, iy),
        wx,
    );
    let r1 = row(
        tap(ix, iy + 1),
        tap(ix + 1, iy + 1),
        tap(ix + 2, iy + 1),
        tap(ix + 3, iy + 1),
        wx,
    );
    let r2 = row(
        tap(ix, iy + 2),
        tap(ix + 1, iy + 2),
        tap(ix + 2, iy + 2),
        tap(ix + 3, iy + 2),
        wx,
    );
    let r3 = row(
        tap(ix, iy + 3),
        tap(ix + 1, iy + 3),
        tap(ix + 2, iy + 3),
        tap(ix + 3, iy + 3),
        wx,
    );

    return r1 * wy.y + r0 * wy.x + r2 * wy.z + r3 * wy.w;
}
