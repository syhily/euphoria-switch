#![allow(clippy::unwrap_used)]

use yu_engine::host_ui::boot_progress;
use yu_engine::host_ui::finish_boot_progress;
use yu_engine::host_ui::report_boot_progress;

#[test]
fn boot_progress_tracks_active_stage_and_ready_reset() {
    report_boot_progress("mount", "mounting game data");
    let active = boot_progress();
    assert!(active.active);
    assert_eq!(active.stage, "mount");
    assert_eq!(active.detail, "mounting game data");

    finish_boot_progress();
    let done = boot_progress();
    assert!(!done.active);
    assert_eq!(done.stage, "ready");
    assert!(done.detail.is_empty());
}
