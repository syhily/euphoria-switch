use std::collections::BTreeSet;
use yu_engine::engine::*;
use yu_vm::input::InputTimeline;

#[test]
fn consumed_pulse_writes_an_unpressed_successor_frame() {
    let mut timeline = InputTimeline::new();
    let mut pulses = BTreeSet::from(["MOUSE_U".to_string()]);
    let held = BTreeSet::new();
    write_input_timeline(&mut timeline, 1, &held, &pulses, (512, 384));
    assert!(timeline
        .effective_shared(1)
        .expect("pulse frame")
        .is_pressed("MOUSE_U"));

    timeline.prune_before(1);
    expire_input_pulses(&mut pulses, &mut timeline, 1, &held, (512, 384));
    timeline.prune_before(2);

    assert!(pulses.is_empty());
    assert!(!timeline
        .effective_shared(2)
        .expect("release frame")
        .is_pressed("MOUSE_U"));
    assert_eq!(timeline.at(2).expect("release frame").cursor, (512, 384));
    assert!(!timeline
        .effective_shared(3)
        .expect("idle frame")
        .is_pressed("MOUSE_U"));
}

#[test]
fn held_buttons_survive_pulse_expiration() {
    let mut timeline = InputTimeline::new();
    let mut pulses = BTreeSet::from(["MOUSE_D".to_string()]);
    let held = BTreeSet::from(["KEY_Z".to_string()]);
    expire_input_pulses(&mut pulses, &mut timeline, 8, &held, (1, 2));
    let frame = timeline.at(9).expect("release frame");
    assert!(frame.is_pressed("KEY_Z"));
    assert!(!frame.is_pressed("MOUSE_D"));
}
