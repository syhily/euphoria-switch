use euphoria_windows::input::button_name_for_vk;

#[test]
fn vk_mapping_matches_original_windows_keys() {
    assert_eq!(button_name_for_vk(0x0d).as_deref(), Some("KEY_ENTER"));
    assert_eq!(button_name_for_vk(0x1b).as_deref(), Some("KEY_ESC"));
    assert_eq!(button_name_for_vk(0x08).as_deref(), Some("KEY_BS"));
    assert_eq!(button_name_for_vk(0x2e).as_deref(), Some("KEY_DELETE"));
    assert_eq!(button_name_for_vk(u16::from(b'H')).as_deref(), Some("KEY_H"));
    assert_eq!(button_name_for_vk(0x7b).as_deref(), Some("KEY_F12"));
    assert_eq!(button_name_for_vk(0x69).as_deref(), Some("KEY_NUM9"));
    assert_eq!(button_name_for_vk(0x2d).as_deref(), Some("KEY_INSERT"));
    for vk in [
        0x08u16, 0x09, 0x0d, 0x10, 0x11, 0x12, 0x1b, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2d, 0x2e,
        0x6a, 0x6b, 0x6d, 0x6e, 0x6f, 0x90, 0x91,
    ] {
        let name = button_name_for_vk(vk).unwrap();
        let base = name.strip_prefix("KEY_").unwrap();
        assert!(
            yu_model::input::button_code(base).is_some(),
            "VK {vk:#x} mapped to {name} which is not in engine button ABI"
        );
    }
    for letter in b'A'..=b'Z' {
        let name = button_name_for_vk(u16::from(letter)).unwrap();
        assert!(yu_model::input::button_code(name.strip_prefix("KEY_").unwrap()).is_some());
    }
    for n in 0..10u16 {
        let main_k = button_name_for_vk(0x30 + n).unwrap();
        let pad_k = button_name_for_vk(0x60 + n).unwrap();
        assert!(yu_model::input::button_code(main_k.trim_start_matches("KEY_")).is_some());
        assert!(yu_model::input::button_code(pad_k.trim_start_matches("KEY_")).is_some());
    }
}

#[test]
fn window_point_maps_into_aspect_fitted_game_viewport() {
    let (cx, cy) = yu_host::viewport::window_point_to_game(640.0, 360.0, 1280.0, 720.0, 1024, 768).unwrap();
    assert!((cx - 512).abs() <= 1);
    assert!((cy - 384).abs() <= 1);
    assert!(yu_host::viewport::window_point_to_game(10.0, 10.0, 1280.0, 720.0, 1024, 768).is_none());
}
