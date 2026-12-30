use crate::viewport::Viewport;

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

pub fn overlay_viewport(
    geometry: CursorGeometry,
    output: (u32, u32),
    game: (u32, u32),
    cursor: (i64, i64),
) -> (f32, f32, f32, f32) {
    overlay_viewport_subpixel(geometry, output, game, (cursor.0 as f32, cursor.1 as f32))
}

pub fn overlay_viewport_subpixel(
    geometry: CursorGeometry,
    output: (u32, u32),
    game: (u32, u32),
    cursor: (f32, f32),
) -> (f32, f32, f32, f32) {
    overlay_viewport_in(
        geometry,
        output,
        Viewport::new(output.0, output.1, game.0, game.1),
        game,
        cursor,
    )
}

pub fn overlay_viewport_in(
    geometry: CursorGeometry,
    output: (u32, u32),
    viewport: Viewport,
    game: (u32, u32),
    cursor: (f32, f32),
) -> (f32, f32, f32, f32) {
    let origin_x = (viewport.x + cursor.0 * viewport.width / game.0.saturating_sub(1).max(1) as f32)
        .clamp(0.0, output.0.saturating_sub(1) as f32);
    let origin_y = (viewport.y + cursor.1 * viewport.height / game.1.saturating_sub(1).max(1) as f32)
        .clamp(0.0, output.1.saturating_sub(1) as f32);
    let height = pointer_height(output.1, geometry.base_height);
    let width = height * geometry.src_w as f32 / geometry.src_h as f32;
    let icon_scale = height / geometry.src_h as f32;
    (
        origin_x - geometry.hotspot.0 * icon_scale,
        origin_y - geometry.hotspot.1 * icon_scale,
        width,
        height,
    )
}
