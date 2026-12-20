struct ExactParams {
    dst_w: u32,
    dst_h: u32,
    src_tex_w: u32,
    src_tex_h: u32,
    mask_tex_w: u32,
    mask_tex_h: u32,
    clip_x0: i32,
    clip_y0: i32,
    clip_w: u32,
    clip_h: u32,
    layer_a: i32,
    mode_code: u32,
    flags: u32,
    t: i32,
    ta: i32,
    pad0: u32,
    left: f32,
    top: f32,
    dest_w: f32,
    dest_h: f32,
    uv0: f32,
    uv1: f32,
    uv2: f32,
    uv3: f32,
};

@group(0) @binding(0) var out_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_tex: texture_2d<f32>;
@group(0) @binding(3) var<uniform> u: ExactParams;
@group(0) @binding(4) var tbl0: texture_2d<u32>;
@group(0) @binding(5) var tbl1: texture_2d<u32>;
@group(0) @binding(6) var tbl2: texture_2d<u32>;
@group(0) @binding(7) var tbl3: texture_2d<u32>;
@group(0) @binding(8) var<storage, read_write> buf_dst: array<u32>;
@group(0) @binding(9) var<storage, read_write> buf_src: array<u32>;
@group(0) @binding(10) var<storage, read_write> buf_mask: array<u32>;
@group(0) @binding(11) var dst_tex: texture_2d<f32>;
@group(0) @binding(12) var<storage, read_write> row_states: array<u32>;
