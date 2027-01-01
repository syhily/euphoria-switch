use yu_engine::engine::Engine;
use yu_gfx::CompositorFrame;
use yu_gfx::LayerId;
use yu_gfx::LayerStatus;
use yu_gfx::RectI;
use yu_gfx::SizeU32;
use yu_model::input::InputSettings;

use crate::pointer::CursorInput;
use crate::pointer::CursorState;
use crate::pointer::cursor_frame;

pub fn pointer_is_hand(frame: Option<&CompositorFrame>, cursor: (i64, i64)) -> bool {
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

pub fn pointer_hand(settings: Option<&InputSettings>, frame: Option<&CompositorFrame>, cursor: (i64, i64)) -> bool {
    pointer_hand_for(
        settings.map_or(0, |settings| settings.cursor),
        pointer_is_hand(frame, cursor),
    )
}

pub fn pointer_hand_for(cursor_index: i64, over_button: bool) -> bool {
    match cursor_index {
        11 => true,
        0 => over_button,
        _ => false,
    }
}

pub struct PointerVisibility {
    state: CursorState,
    last_cursor: (i64, i64),
    last_mode: Option<u8>,
}

impl PointerVisibility {
    pub fn new(cursor: (i64, i64)) -> Self {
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

    pub fn visible(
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

pub fn is_button_layer(id: &LayerId) -> bool {
    const MARKER: &[u8] = b".BTN.";
    id.as_bytes()
        .windows(MARKER.len())
        .any(|window| window.iter().zip(MARKER).all(|(a, b)| a.eq_ignore_ascii_case(b)))
}

pub fn rect_contains(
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

pub trait CursorSink {
    fn set_cursor(&mut self, x: i64, y: i64);
}

impl CursorSink for Engine {
    fn set_cursor(&mut self, x: i64, y: i64) {
        Engine::set_cursor(self, x, y);
    }
}

pub fn sync_cursor_state(cursor: (i64, i64), sent: &mut Option<(i64, i64)>, sink: &mut impl CursorSink) {
    if *sent != Some(cursor) {
        sink.set_cursor(cursor.0, cursor.1);
        *sent = Some(cursor);
    }
}
