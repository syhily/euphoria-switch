use yu_render::soft::Texture;
pub fn solid(w: u32, h: u32, px: [u8; 4]) -> Texture {
    Texture {
        width: w,
        height: h,
        rgba: px.iter().copied().cycle().take((w * h * 4) as usize).collect(),
    }
}
