use yu_gfx::surface::Texture;

pub(crate) fn generated(width: u32, height: u32) -> Texture {
    Texture {
        width,
        height,
        rgba: (0..width * height)
            .flat_map(|i| {
                [
                    (37 * i + 11) as u8,
                    (73 * i + 7) as u8,
                    (29 * i + 101) as u8,
                    (53 * i + 23) as u8,
                ]
            })
            .collect(),
    }
}
