use yu_gfx::{CompositorFrame, LayerId, LayerStatus, RectI, SizeU32};
use yu_rt::input::InputSettings;

pub(crate) fn pointer_is_hand(frame: Option<&CompositorFrame>, cursor: (i64, i64)) -> bool {
    let Some(frame) = frame else {
        return false;
    };
    frame.layers.iter().any(|layer| {
        layer.visible
            && layer.alpha > 0
            && layer.status == LayerStatus::Executable
            && rect_contains(
                layer.image_size(),
                layer.transform.x,
                layer.transform.y,
                layer.affine_scale(),
                layer.clip,
                cursor,
            )
            && is_button_layer(&layer.id)
    })
}

pub(crate) fn pointer_hand(
    settings: Option<&InputSettings>,
    frame: Option<&CompositorFrame>,
    cursor: (i64, i64),
) -> bool {
    pointer_hand_for(
        settings.map_or(0, |settings| settings.cursor),
        pointer_is_hand(frame, cursor),
    )
}

pub(crate) fn pointer_hand_for(cursor_index: i64, over_button: bool) -> bool {
    match cursor_index {
        11 => true,
        0 => over_button,
        _ => false,
    }
}

fn is_button_layer(id: &LayerId) -> bool {
    const MARKER: &[u8] = b".BTN.";
    id.as_bytes().windows(MARKER.len()).any(|window| {
        window
            .iter()
            .zip(MARKER)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
    })
}

fn rect_contains(
    size: Option<SizeU32>,
    x: f64,
    y: f64,
    scale: (f64, f64),
    clip: Option<RectI>,
    cursor: (i64, i64),
) -> bool {
    let Some(size) = size else {
        return false;
    };
    let raw_width = f64::from(size.width);
    let raw_height = f64::from(size.height);
    let mut left = x + raw_width * scale.0.min(0.0);
    let mut top = y + raw_height * scale.1.min(0.0);
    let mut width = raw_width * scale.0.abs();
    let mut height = raw_height * scale.1.abs();

    if let Some(clip) = clip {
        let clip_left = clip.x as f64;
        let clip_top = clip.y as f64;
        let clip_right = clip_left + clip.width.max(0) as f64;
        let clip_bottom = clip_top + clip.height.max(0) as f64;
        left = left.max(clip_left);
        top = top.max(clip_top);
        width = (left + width).min(clip_right) - left;
        height = (top + height).min(clip_bottom) - top;
    }

    if width <= 0.0 || height <= 0.0 {
        return false;
    }
    let px = cursor.0 as f64;
    let py = cursor.1 as f64;
    px >= left && px < left + width && py >= top && py < top + height
}

#[cfg(test)]
mod tests {
    use super::{is_button_layer, pointer_hand, pointer_hand_for, pointer_is_hand, rect_contains};
    use yu_gfx::layer::{LayerId, RectI, SizeU32};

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
}
