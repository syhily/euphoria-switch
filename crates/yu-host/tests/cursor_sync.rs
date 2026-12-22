#![allow(clippy::unwrap_used)]

use yu_host::cursor_sync::CursorSink;
use yu_host::cursor_sync::sync_cursor_state;

#[derive(Default)]
struct CursorLog {
    positions: Vec<(i64, i64)>,
}

impl CursorSink for CursorLog {
    fn set_cursor(&mut self, x: i64, y: i64) {
        self.positions.push((x, y));
    }
}

#[test]
fn cursor_sync_sends_initial_position_and_only_actual_changes() {
    let mut sent = None;
    let mut log = CursorLog::default();
    sync_cursor_state((512, 384), &mut sent, &mut log);
    sync_cursor_state((512, 384), &mut sent, &mut log);
    sync_cursor_state((513, 384), &mut sent, &mut log);
    sync_cursor_state((513, 384), &mut sent, &mut log);
    sync_cursor_state((512, 384), &mut sent, &mut log);

    assert_eq!(log.positions, vec![(512, 384), (513, 384), (512, 384)]);
    assert_eq!(sent, Some((512, 384)));
}
