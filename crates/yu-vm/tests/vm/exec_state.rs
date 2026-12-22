use yu_vm::vm::ExecState;
use yu_vm::vm::HostClock;
use yu_vm::vm::take_skip_flag;

#[test]
fn exec_state_starts_with_one_frame() {
    let st = ExecState::new(3, 7);
    assert_eq!(st.frames.len(), 1);
    assert_eq!(st.pc, 7);
    assert_eq!(st.script_id, 3);
}

#[test]
fn skip_is_consumed_once() {
    let mut skip = true;
    assert!(take_skip_flag(&mut skip));
    assert!(!take_skip_flag(&mut skip));
    assert!(!skip);
}

#[test]
fn host_clock_advances_with_wall_time() {
    let anchor = std::time::Instant::now() - std::time::Duration::from_millis(50);
    let clock = HostClock::new(anchor, 1_000);
    let now = clock.now_ms();
    assert!(
        (1_050..1_500).contains(&now),
        "the anchor should add 50ms of wall clock to base_ms; got {now}"
    );
}
