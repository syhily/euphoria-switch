#![allow(clippy::unwrap_used)]

use yu_host::ARROW_HOTSPOT_X;
use yu_host::ARROW_HOTSPOT_Y;
use yu_host::ARROW_SRC_H;
use yu_host::ARROW_SRC_W;
use yu_host::HAND_HOTSPOT_X;
use yu_host::HAND_HOTSPOT_Y;
use yu_host::HAND_SRC_H;
use yu_host::HAND_SRC_W;
use yu_host::viewport::PointerRectParams;
use yu_host::viewport::pointer_origin;
use yu_host::viewport::pointer_rect;

const SHAPES: [(u32, u32, f32, (f32, f32)); 2] = [
    (ARROW_SRC_W, ARROW_SRC_H, 26.0, (ARROW_HOTSPOT_X, ARROW_HOTSPOT_Y)),
    (HAND_SRC_W, HAND_SRC_H, 30.0, (HAND_HOTSPOT_X, HAND_HOTSPOT_Y)),
];

#[test]
fn pointer_hotspot_follows_the_game_cursor() {
    for (src_w, src_h, height, hotspot) in SHAPES {
        let (x, y, width, drawn_height) = pointer_rect(PointerRectParams {
            output_w: 1280,
            output_h: 720,
            game_w: 1024,
            game_h: 768,
            cursor: (512, 384),
            src_w,
            src_h,
            height,
            hotspot,
        });
        let (origin_x, origin_y) = pointer_origin(1280, 720, 1024, 768, (512, 384));
        let scale = height / src_h as f32;

        assert!((x + hotspot.0 * scale - origin_x).abs() < 0.001);
        assert!((y + hotspot.1 * scale - origin_y).abs() < 0.001);
        assert!((width - height * src_w as f32 / src_h as f32).abs() < 0.001);
        assert_eq!(drawn_height, height);
    }
}

#[test]
fn pointer_stays_inside_the_output() {
    for (src_w, src_h, height, hotspot) in SHAPES {
        let (x, y, width, drawn_height) = pointer_rect(PointerRectParams {
            output_w: 1280,
            output_h: 720,
            game_w: 1024,
            game_h: 768,
            cursor: (0, 0),
            src_w,
            src_h,
            height,
            hotspot,
        });
        assert!(x >= 0.0 && y >= 0.0);
        assert!(x + width <= 1280.0);
        assert!(y + drawn_height <= 720.0);
    }
}
