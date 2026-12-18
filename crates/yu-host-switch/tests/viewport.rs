use yu_host_switch::viewport::{fit_viewport, pointer_origin};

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

#[test]
fn pointer_hotspot_reaches_the_bottom_game_row() {
    assert_eq!(
        pointer_origin(1280, 720, 1024, 768, (0, 767)),
        (160.0, 719.0)
    );
}
