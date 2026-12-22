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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn fit_viewport_rect(out_w: f64, out_h: f64, game_w: f64, game_h: f64) -> ViewportRect {
    let out_w = out_w.max(1.0);
    let out_h = out_h.max(1.0);
    let game_w = game_w.max(1.0);
    let game_h = game_h.max(1.0);
    let scale = (out_w / game_w).min(out_h / game_h);
    let width = game_w * scale;
    let height = game_h * scale;
    ViewportRect {
        x: (out_w - width) * 0.5,
        y: (out_h - height) * 0.5,
        width,
        height,
    }
}

pub fn window_point_to_game(
    x: f64,
    y_from_top: f64,
    view_w: f64,
    view_h: f64,
    game_w: u32,
    game_h: u32,
) -> Option<(i64, i64)> {
    if view_w <= 0.0 || view_h <= 0.0 || game_w == 0 || game_h == 0 {
        return None;
    }
    let rect = fit_viewport_rect(view_w, view_h, f64::from(game_w), f64::from(game_h));
    let nx = (x - rect.x) / rect.width;
    let ny = (y_from_top - rect.y) / rect.height;
    if !(0.0..=1.0).contains(&nx) || !(0.0..=1.0).contains(&ny) {
        return None;
    }
    let gx = (nx * f64::from(game_w.saturating_sub(1))).round() as i64;
    let gy = (ny * f64::from(game_h.saturating_sub(1))).round() as i64;
    Some((gx, gy))
}

pub fn game_point_to_window(gx: i64, gy: i64, view_w: f64, view_h: f64, game_w: u32, game_h: u32) -> (f64, f64) {
    let rect = fit_viewport_rect(view_w, view_h, f64::from(game_w), f64::from(game_h));
    let fx = if game_w > 1 {
        (gx as f64 / f64::from(game_w - 1)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let fy = if game_h > 1 {
        (gy as f64 / f64::from(game_h - 1)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (rect.x + rect.width * fx, rect.y + rect.height * fy)
}
