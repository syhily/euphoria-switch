use yu_engine::engine::Engine;

#[cfg(target_os = "horizon")]
mod display;
#[cfg(target_os = "horizon")]
mod events;
#[cfg(target_os = "horizon")]
pub use display::Display;

pub trait CursorSink {
    fn set_cursor(&mut self, x: i64, y: i64);
}

impl CursorSink for Engine {
    fn set_cursor(&mut self, x: i64, y: i64) {
        Engine::set_cursor(self, x, y);
    }
}

pub fn sync_cursor_state(
    cursor: (i64, i64),
    sent: &mut Option<(i64, i64)>,
    sink: &mut impl CursorSink,
) {
    if *sent != Some(cursor) {
        sink.set_cursor(cursor.0, cursor.1);
        *sent = Some(cursor);
    }
}

pub fn config_visible(engine: &Engine) -> bool {
    engine.last_frame().is_some_and(|frame| {
        frame.layers.iter().any(|layer| {
            layer.visible
                && layer
                    .id
                    .as_bytes()
                    .windows(b"ES.CONFIG.".len())
                    .any(|part| part == b"ES.CONFIG.")
        })
    })
}
