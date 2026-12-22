use yu_host::viewport::PointerRectParams;
use yu_host::viewport::pointer_rect;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorGeometry {
    pub src_w: u32,
    pub src_h: u32,
    pub base_height: f32,
    pub hotspot: (f32, f32),
}

pub const SWITCH_ARROW_BASE_HEIGHT: f32 = 44.0;
pub const SWITCH_HAND_BASE_HEIGHT: f32 = 48.0;

pub fn pointer_height(output_height: u32, base_height: f32) -> f32 {
    (output_height as f32 * base_height / 720.0).clamp(20.0, 56.0)
}

pub fn cursor_upload_rows_in_bounds(pixel_len: usize, row_bytes: u32, width: u32, height: u32) -> bool {
    if width == 0 || height == 0 {
        return false;
    }
    let tight_row = u64::from(width) * 4;
    let row = u64::from(row_bytes);
    row >= tight_row && row * u64::from(height) <= pixel_len as u64
}

pub fn overlay_viewport(
    geometry: CursorGeometry,
    output: (u32, u32),
    game: (u32, u32),
    cursor: (i64, i64),
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = pointer_rect(PointerRectParams {
        output_w: output.0,
        output_h: output.1,
        game_w: game.0,
        game_h: game.1,
        cursor,
        src_w: geometry.src_w,
        src_h: geometry.src_h,
        height: pointer_height(output.1, geometry.base_height),
        hotspot: geometry.hotspot,
    });
    (x, y, w, h)
}
