pub fn fit_viewport(output_w: u32, output_h: u32, game_w: u32, game_h: u32) -> (f32, f32, f32, f32) {
    let scale = (output_w as f32 / game_w as f32).min(output_h as f32 / game_h as f32);
    let width = game_w as f32 * scale;
    let height = game_h as f32 * scale;
    (
        (output_w as f32 - width) * 0.5,
        (output_h as f32 - height) * 0.5,
        width,
        height,
    )
}

pub fn pointer_origin(output_w: u32, output_h: u32, game_w: u32, game_h: u32, cursor: (i64, i64)) -> (f32, f32) {
    let viewport = fit_viewport(output_w, output_h, game_w.max(1), game_h.max(1));
    let x = viewport.0 + cursor.0 as f32 * viewport.2 / game_w.saturating_sub(1).max(1) as f32;
    let y = viewport.1 + cursor.1 as f32 * viewport.3 / game_h.saturating_sub(1).max(1) as f32;
    (
        x.clamp(0.0, output_w.saturating_sub(1) as f32),
        y.clamp(0.0, output_h.saturating_sub(1) as f32),
    )
}

#[derive(Clone, Copy, Debug)]
pub struct PointerRectParams {
    pub output_w: u32,
    pub output_h: u32,
    pub game_w: u32,
    pub game_h: u32,
    pub cursor: (i64, i64),
    pub src_w: u32,
    pub src_h: u32,
    pub height: f32,
    pub hotspot: (f32, f32),
}

pub fn pointer_rect(params: PointerRectParams) -> (f32, f32, f32, f32) {
    let PointerRectParams {
        output_w,
        output_h,
        game_w,
        game_h,
        cursor,
        src_w,
        src_h,
        height,
        hotspot,
    } = params;
    let width = height * src_w as f32 / src_h as f32;
    let scale = height / src_h as f32;
    let (origin_x, origin_y) = pointer_origin(output_w, output_h, game_w, game_h, cursor);
    let x = (origin_x - hotspot.0 * scale).clamp(0.0, (output_w as f32 - width).max(0.0));
    let y = (origin_y - hotspot.1 * scale).clamp(0.0, (output_h as f32 - height).max(0.0));
    (x, y, width, height)
}
