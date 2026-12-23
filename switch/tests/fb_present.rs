#![allow(clippy::unwrap_used)]

use euphoria_switch::fb_present::CursorDraw;
use euphoria_switch::fb_present::CursorSprite;
use euphoria_switch::fb_present::OUT_HEIGHT;
use euphoria_switch::fb_present::OUT_WIDTH;
use euphoria_switch::fb_present::blit_scene_and_cursor;
use euphoria_switch::fb_present::letterbox_rect;
use yu_render::core::Surface;

#[test]
fn letterbox_rect_centers_4_by_3_in_16_by_9() {
    assert_eq!(letterbox_rect(1280, 720, 1024, 768), (160, 0, 960, 720));
    assert_eq!(letterbox_rect(1920, 1080, 1024, 768), (240, 0, 1440, 1080));
    assert_eq!(letterbox_rect(1024, 768, 1024, 768), (0, 0, 1024, 768));
    assert_eq!(letterbox_rect(1280, 720, 0, 0), (0, 0, 0, 0));
}

#[test]
fn blit_scene_fills_pillarbox_black_and_nearest_scales() {
    let surf = Surface {
        width: 2,
        height: 2,
        rgba: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255],
    };
    let stride = 1280 * 4;
    let mut buf = vec![0u8; stride * 720];
    blit_scene_and_cursor(&mut buf, stride, 1280, 720, &surf, None);

    let (vx, vy, vw, vh) = letterbox_rect(1280, 720, surf.width, surf.height);
    assert_eq!(&buf[0..4], &[0, 0, 0, 255]);
    let top_left = (vy as usize) * stride + (vx as usize) * 4;
    assert_eq!(&buf[top_left..top_left + 4], &[255, 0, 0, 255]);
    let top_right = (vy as usize) * stride + (vx as usize + vw as usize * 3 / 4) * 4;
    assert_eq!(&buf[top_right..top_right + 4], &[0, 255, 0, 255]);
    let bottom_left = (vy as usize + vh as usize * 3 / 4) * stride + (vx as usize) * 4;
    assert_eq!(&buf[bottom_left..bottom_left + 4], &[0, 0, 255, 255]);
    assert_eq!(&buf[1270 * 4..1271 * 4], &[0, 0, 0, 255]);
}

#[test]
fn cursor_blends_alpha_over_scene_and_clips_to_edges() {
    let surf = Surface {
        width: 1024,
        height: 768,
        rgba: vec![100, 100, 100, 255]
            .into_iter()
            .cycle()
            .take(1024 * 768 * 4)
            .collect(),
    };
    // 2x2 cursor: top-left opaque red, rest fully transparent
    let pixels = vec![255u8, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let stride = OUT_WIDTH as usize * 4;
    let mut buf = vec![0u8; stride * OUT_HEIGHT as usize];
    let draw = CursorDraw {
        sprite: CursorSprite {
            rgba: &pixels,
            width: 2,
            height: 2,
            row_bytes: 8,
        },
        x: 100,
        y: 100,
        height_px: 20.0,
        hotspot: (0.0, 0.0),
    };
    blit_scene_and_cursor(&mut buf, stride, OUT_WIDTH, OUT_HEIGHT, &surf, Some(draw));
    let (vx, _, _, _) = letterbox_rect(OUT_WIDTH, OUT_HEIGHT, 1024, 768);
    let scale: f32 = 960.0 / 1024.0;
    let sx = (vx as f32 + 100.0 * scale).round() as usize;
    let sy = (100.0f32 * 720.0 / 768.0).round() as usize;
    let idx = sy * stride + sx * 4;
    assert_eq!(&buf[idx..idx + 3], &[255, 0, 0]);
    // Transparent corner pixel leaves scene color untouched
    let idx2 = (sy + 19) * stride + (sx + 19) * 4;
    assert_eq!(&buf[idx2..idx2 + 3], &[100, 100, 100]);

    // Offscreen cursor does not panic
    let mut draw_off = draw_at_edge(pixels.clone(), -50, -50);
    blit_scene_and_cursor(&mut buf, stride, OUT_WIDTH, OUT_HEIGHT, &surf, Some(draw_off));
    draw_off = draw_at_edge(pixels, 99999, 99999);
    blit_scene_and_cursor(&mut buf, stride, OUT_WIDTH, OUT_HEIGHT, &surf, Some(draw_off));
}

fn draw_at_edge(pixels: Vec<u8>, x: i64, y: i64) -> CursorDraw<'static> {
    let leaked: &'static [u8] = Box::leak(pixels.into_boxed_slice());
    CursorDraw {
        sprite: CursorSprite {
            rgba: leaked,
            width: 2,
            height: 2,
            row_bytes: 8,
        },
        x,
        y,
        height_px: 20.0,
        hotspot: (0.0, 0.0),
    }
}
