pub(crate) fn fit_viewport(
    output_w: u32,
    output_h: u32,
    game_w: u32,
    game_h: u32,
) -> (f32, f32, f32, f32) {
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

#[cfg(test)]
mod tests {
    use super::fit_viewport;

    #[test]
    fn viewport_is_centered_and_preserves_aspect_ratio() {
        assert_eq!(
            fit_viewport(1280, 720, 1024, 768),
            (160.0, 0.0, 960.0, 720.0)
        );
        assert_eq!(
            fit_viewport(1920, 1080, 1024, 768),
            (240.0, 0.0, 1440.0, 1080.0)
        );
    }
}
