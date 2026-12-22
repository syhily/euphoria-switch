#![allow(clippy::unwrap_used)]

use euphoria_switch::gamepad::HidAnalogStickState;
use euphoria_switch::gamepad::PHYSICAL_BUTTONS;
use euphoria_switch::gamepad::axis_events;
use euphoria_switch::gamepad::button_transitions;

#[test]
fn l3_r3_zl_zr_emit_slots_7_8_15_16() {
    let held = (1u64 << 4) | (1u64 << 5) | (1u64 << 8) | (1u64 << 9);
    let mut events = button_transitions(held, 0);
    events.sort_unstable_by_key(|&(slot, _)| slot);
    assert_eq!(events, [(7, true), (8, true), (15, true), (16, true)]);

    let released = button_transitions(0, held);
    let mut released = released;
    released.sort_unstable_by_key(|&(slot, _)| slot);
    assert_eq!(released, [(7, false), (8, false), (15, false), (16, false)]);

    assert!(button_transitions(held, held).is_empty());
}

#[test]
fn right_stick_x_is_sampled_on_axis_8_with_deadzone_and_sign() {
    let sticks = [
        HidAnalogStickState { x: 0, y: 0 },
        HidAnalogStickState { x: -16000, y: -16000 },
    ];
    let axes = axis_events(&sticks);
    assert_eq!(axes.len(), 4);
    assert_eq!(axes[2].0, 7);
    assert!(axes[2].1 > 0.4);
    assert_eq!(axes[3].0, 8);
    assert!(axes[3].1 < -0.4);

    let centered = axis_events(&[sticks[0], HidAnalogStickState { x: 4000, y: 0 }]);
    assert_eq!(centered[3], (8, 0.0));
}

#[test]
fn physical_button_table_matches_libnx_npad_bit_masks_for_all_17_slots() {
    let expected = [
        (0, 1u64 << 0),   // A
        (1, 1u64 << 1),   // B
        (2, 1u64 << 2),   // X
        (3, 1u64 << 3),   // Y
        (4, 1u64 << 11),  // Minus
        (5, 0),           // unbound
        (6, 1u64 << 10),  // Plus
        (7, 1u64 << 4),   // L3
        (8, 1u64 << 5),   // R3
        (9, 1u64 << 6),   // L
        (10, 1u64 << 7),  // R
        (11, 1u64 << 13), // D-pad Up
        (12, 1u64 << 15), // D-pad Down
        (13, 1u64 << 12), // D-pad Left
        (14, 1u64 << 14), // D-pad Right
        (15, 1u64 << 8),  // ZL
        (16, 1u64 << 9),  // ZR
    ];
    assert_eq!(PHYSICAL_BUTTONS, expected);
}

#[test]
fn simultaneous_press_release_and_held_no_repeat_behave_correctly() {
    let a_and_r = (1u64 << 0) | (1u64 << 7);
    let down = button_transitions(a_and_r, 0);
    assert_eq!(down, vec![(0, true), (10, true)]);

    let still_held = button_transitions(a_and_r, a_and_r);
    assert!(still_held.is_empty());

    let partial_release = button_transitions(1u64 << 7, a_and_r);
    assert_eq!(partial_release, vec![(0, false)]);

    let swapped_slots = button_transitions(1u64 << 7, 1u64 << 0);
    assert_eq!(swapped_slots, vec![(0, false), (10, true)]);
}

#[test]
fn unmapped_high_bits_and_stick_slot_mask_never_emit_events() {
    assert!(button_transitions(u64::MAX, u64::MAX).is_empty());
    let all_mask_bits: u64 = PHYSICAL_BUTTONS.iter().fold(0, |acc, (_, m)| acc | m);
    assert_eq!(all_mask_bits.count_ones(), 16);
    let events = button_transitions(1u64 << 31, 0);
    assert!(events.is_empty(), "bit 31 is not part of any slot mask");
}

#[test]
fn stick_full_deflection_including_negative_32768_does_not_overflow_or_panic() {
    let sticks = [
        HidAnalogStickState { x: -32768, y: 32767 },
        HidAnalogStickState { x: 32767, y: -32768 },
    ];
    let axes = axis_events(&sticks);
    assert_eq!(axes[0], (5, -1.0));
    assert!((axes[1].1 - (32767.0 / 32767.0)).abs() < f32::EPSILON || (axes[1].1 - (-32767.0 / 32767.0)).abs() < 1e-4);
    assert!((axes[2].1 - 1.0).abs() < 1e-5);
    assert_eq!(axes[3], (8, 1.0));

    let extreme = axis_events(&[
        HidAnalogStickState {
            x: i32::MIN,
            y: i32::MIN,
        },
        HidAnalogStickState {
            x: i32::MAX,
            y: i32::MAX,
        },
    ]);
    for (_, v) in &extreme {
        assert!(v.is_finite() && (-1.0..=1.0).contains(v));
    }
}

#[test]
fn pointer_stick_deadzone_and_wheel_deadzone_are_independent() {
    use euphoria_switch::gamepad::POINTER_DEADZONE_RAW;

    let inside = axis_events(&[
        HidAnalogStickState {
            x: POINTER_DEADZONE_RAW - 1,
            y: -POINTER_DEADZONE_RAW + 1,
        },
        HidAnalogStickState::default(),
    ]);
    assert_eq!(inside[0].1, 0.0);
    assert_eq!(inside[1].1, 0.0);

    let at_edge = axis_events(&[
        HidAnalogStickState {
            x: POINTER_DEADZONE_RAW + 1,
            y: -(POINTER_DEADZONE_RAW + 1),
        },
        HidAnalogStickState::default(),
    ]);
    assert!(at_edge[0].1 > 0.0 && at_edge[0].1 < 0.01);
    assert!(at_edge[1].1 > 0.0 && at_edge[1].1 < 0.01);

    let full = axis_events(&[
        HidAnalogStickState { x: 32767, y: -32768 },
        HidAnalogStickState::default(),
    ]);
    assert_eq!(full[0].1, 1.0);
    assert!((full[1].1 - 1.0).abs() < 1e-4);

    let right_centered = axis_events(&[
        HidAnalogStickState::default(),
        HidAnalogStickState { x: 7999, y: -7999 },
    ]);
    assert_eq!(right_centered[2].1, 0.0);
    assert_eq!(right_centered[3].1, 0.0);
    let right_on = axis_events(&[
        HidAnalogStickState::default(),
        HidAnalogStickState { x: 8000, y: -8000 },
    ]);
    assert!((right_on[2].1 - (8000.0 / 32767.0)).abs() < 1e-6);
    assert!((right_on[3].1 - (8000.0 / 32767.0)).abs() < 1e-6);
}

#[test]
fn axis_event_order_and_sign_convention_matches_screen_coordinates() {
    let sticks = [
        HidAnalogStickState { x: 0, y: 20000 },
        HidAnalogStickState { x: 0, y: 20000 },
    ];
    let axes = axis_events(&sticks);
    assert_eq!(axes.iter().map(|(a, _)| *a).collect::<Vec<_>>(), vec![5, 6, 7, 8]);
    assert!(axes[1].1 < 0.0, "stick up (positive libnx y) maps to negative screen y");
    assert!(axes[2].1 < 0.0);
}
