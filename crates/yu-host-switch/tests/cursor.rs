use yu_gfx::layer::{LayerId, RectI, SizeU32};
use yu_host_switch::cursor::{
    is_button_layer, pointer_hand, pointer_hand_for, pointer_is_hand, rect_contains,
    PointerVisibility,
};

#[test]
fn button_layer_ids_are_detected() {
    assert!(is_button_layer(&LayerId::new(b"ES.CONFIG.BTN.BACK.ON")));
    assert!(is_button_layer(&LayerId::new(b"es.gamemain.btn.save.on")));
    assert!(!is_button_layer(&LayerId::new(b"ES.CONFIG.BG")));
}

#[test]
fn rect_hit_test_uses_scaled_size_and_clip() {
    let size = Some(SizeU32 {
        width: 100,
        height: 40,
    });
    assert!(rect_contains(size, 10.0, 20.0, (1.0, 1.0), None, (50, 30)));
    assert!(!rect_contains(
        size,
        10.0,
        20.0,
        (1.0, 1.0),
        None,
        (110, 30)
    ));
    assert!(rect_contains(size, 10.0, 20.0, (2.0, 1.0), None, (180, 30)));
    assert!(!rect_contains(
        size,
        10.0,
        20.0,
        (1.0, 1.0),
        Some(RectI {
            x: 10,
            y: 20,
            width: 50,
            height: 20
        }),
        (70, 30)
    ));
}

#[test]
fn hand_defaults_to_false_without_a_frame() {
    assert!(!pointer_is_hand(None, (100, 100)));
}

#[test]
fn engine_cursor_index_selects_the_pointer_image() {
    use yu_rt::input::InputSettings;
    let hand = InputSettings {
        cursor: 11,
        ..Default::default()
    };
    let arrow = InputSettings {
        cursor: 0,
        ..Default::default()
    };
    let text = InputSettings {
        cursor: 1,
        ..Default::default()
    };
    assert!(
        pointer_hand(Some(&hand), None, (100, 100)),
        "CURSOR=11 draws the hand without a button layer"
    );
    assert!(!pointer_hand(Some(&arrow), None, (100, 100)));
    assert!(!pointer_hand(Some(&text), None, (100, 100)));
    assert!(!pointer_hand(None, None, (100, 100)));
    assert!(pointer_hand_for(11, false));
    assert!(
        pointer_hand_for(0, true),
        "default arrow keeps the hover hand"
    );
    assert!(!pointer_hand_for(0, false));
    for index in (1..=13).filter(|index| *index != 11) {
        assert!(
            !pointer_hand_for(index, true),
            "CURSOR={index} is not the hand"
        );
    }
}

#[test]
fn pointer_visibility_follows_mode_time_and_activity() {
    use yu_rt::input::InputSettings;
    let settings = InputSettings {
        mouse_mode: 1,
        mouse_time_ms: 2500,
        click_reactive: false,
        wheel_reactive: false,
        ..Default::default()
    };
    let idle = |_| 0;
    let mut vis = PointerVisibility::new((100, 100));
    assert!(vis.visible(Some(&settings), (100, 100), idle, 0));
    assert!(
        vis.visible(Some(&settings), (100, 100), idle, 100_000),
        "idle MODE 1 keeps the initial shown cursor until a key arms the timer"
    );
    assert!(
        vis.visible(
            Some(&settings),
            (100, 100),
            |code| if code == 0 { 1 } else { 0 },
            1_000
        ),
        "a key press arms the timer without hiding immediately"
    );
    assert!(
        vis.visible(Some(&settings), (100, 100), idle, 3_500),
        "at TIME exactly"
    );
    assert!(
        !vis.visible(Some(&settings), (100, 100), idle, 3_501),
        "hidden one ms after TIME"
    );
    assert!(
        vis.visible(Some(&settings), (110, 100), idle, 4_000),
        "pointer motion while armed shows it again"
    );
    assert!(
        vis.visible(Some(&settings), (110, 100), idle, 50_000),
        "shown and disarmed stays visible"
    );

    let mut vis = PointerVisibility::new((100, 100));
    let click = |code| if code == 1 { 1 } else { 0 };
    assert!(vis.visible(
        Some(&settings),
        (100, 100),
        |code| if code == 0 { 1 } else { 0 },
        1_000
    ));
    assert!(!vis.visible(Some(&settings), (100, 100), idle, 3_501));
    assert!(
        !vis.visible(Some(&settings), (100, 100), click, 4_000),
        "CLICK is not reactive in this mode"
    );
    let mut reactive = settings.clone();
    reactive.click_reactive = true;
    let mut vis = PointerVisibility::new((100, 100));
    assert!(vis.visible(
        Some(&reactive),
        (100, 100),
        |code| if code == 0 { 1 } else { 0 },
        1_000
    ));
    assert!(!vis.visible(Some(&reactive), (100, 100), idle, 3_501));
    assert!(
        vis.visible(Some(&reactive), (100, 100), click, 4_000),
        "a reactive click wakes the cursor"
    );

    let hidden = InputSettings {
        mouse_mode: 0,
        ..settings.clone()
    };
    let shown = InputSettings {
        mouse_mode: 2,
        ..settings.clone()
    };
    let mut vis = PointerVisibility::new((100, 100));
    assert!(
        !vis.visible(Some(&hidden), (100, 100), idle, 0),
        "MODE 0 hides"
    );
    assert!(
        vis.visible(Some(&shown), (100, 100), idle, 1),
        "MODE 2 shows"
    );
    assert!(
        vis.visible(
            Some(&shown),
            (100, 100),
            |code| if code == 0 { 1 } else { 0 },
            2
        ),
        "MODE 2 never auto-hides"
    );
    assert!(vis.visible(Some(&shown), (100, 100), idle, 100_000));
}
