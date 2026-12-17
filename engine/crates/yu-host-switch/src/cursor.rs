use yu_gfx::{CompositorFrame, LayerId, LayerStatus, RectI, SizeU32};
use yu_platform::input::{cursor_frame, CursorInput, CursorState};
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

pub(crate) struct PointerVisibility {
    state: CursorState,
    last_cursor: (i64, i64),
    last_mode: Option<u8>,
}

impl PointerVisibility {
    pub(crate) fn new(cursor: (i64, i64)) -> Self {
        Self {
            state: CursorState {
                shown: true,
                awake: false,
                wake_ms: 0,
            },
            last_cursor: cursor,
            last_mode: None,
        }
    }

    pub(crate) fn visible(
        &mut self,
        settings: Option<&InputSettings>,
        cursor: (i64, i64),
        counter: impl Fn(u16) -> i64,
        now_ms: u64,
    ) -> bool {
        let Some(settings) = settings else {
            return true;
        };
        if self.last_mode != Some(settings.mouse_mode) {
            match settings.mouse_mode {
                0 => {
                    self.state.shown = false;
                    self.state.awake = false;
                }
                1 => {
                    if !self.state.awake && !self.state.shown {
                        self.state.shown = true;
                    }
                }
                _ => {
                    self.state.shown = true;
                    self.state.awake = false;
                }
            }
            self.last_mode = Some(settings.mouse_mode);
        }
        let input = CursorInput {
            keyboard: counter(0) > 0,
            key_flag: false,
            mouse_moved: cursor != self.last_cursor,
            move_counter: counter(7),
            click_counters: [counter(1), counter(2), counter(4)],
            wheel_counters: [counter(5), counter(6)],
        };
        self.last_cursor = cursor;
        let frame = cursor_frame(settings, self.state, input, now_ms);
        self.state = frame.state;
        self.state.shown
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
    use super::{
        is_button_layer, pointer_hand, pointer_hand_for, pointer_is_hand, rect_contains,
        PointerVisibility,
    };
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
}
