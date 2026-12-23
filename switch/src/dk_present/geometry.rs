#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl QuadRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn is_degenerate(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
}

pub fn letterbox_rect(out_w: u32, out_h: u32, game_w: u32, game_h: u32) -> QuadRect {
    if out_w == 0 || out_h == 0 || game_w == 0 || game_h == 0 {
        return QuadRect::new(0.0, 0.0, 0.0, 0.0);
    }
    let (x, y, w, h) = yu_host::viewport::fit_viewport(out_w, out_h, game_w, game_h);
    QuadRect::new(x, y, w, h)
}

pub fn premultiply_rgba(rgba: &[u8], width: u32, height: u32, src_row_bytes: usize) -> Vec<u8> {
    let tight_row = width as usize * 4;
    let row_bytes = src_row_bytes.max(tight_row);
    let mut out = vec![0u8; tight_row * height as usize];
    for y in 0..height as usize {
        let start = y * row_bytes;
        if start + tight_row > rgba.len() {
            break;
        }
        let src_row = &rgba[start..start + tight_row];
        let dst_row = &mut out[y * tight_row..(y + 1) * tight_row];
        for (src, dst) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
            let a = u32::from(src[3]);
            dst[0] = ((u32::from(src[0]) * a + 127) / 255) as u8;
            dst[1] = ((u32::from(src[1]) * a + 127) / 255) as u8;
            dst[2] = ((u32::from(src[2]) * a + 127) / 255) as u8;
            dst[3] = src[3];
        }
    }
    out
}
