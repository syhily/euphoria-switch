use yu_engine::engine::Engine;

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
