#![allow(clippy::unwrap_used)]

use euphoria_switch::audio::pump::CHANNELS;
use euphoria_switch::audio::pump::DEVICE_FRAMES;
use euphoria_switch::audio::pump::MIX_QUANTUM_FRAMES;
use euphoria_switch::audio::pump::PumpTracker;
use euphoria_switch::audio::pump::RATE;
use euphoria_switch::audio::pump::TARGET_FRAMES;
use euphoria_switch::audio::pump::TARGET_QUEUE_MS;
use euphoria_switch::audio::pump::device_latency_ms;
use euphoria_switch::audio::pump::queued_frames;

fn bytes(frames: usize) -> usize {
    frames * CHANNELS * std::mem::size_of::<i16>()
}

#[test]
fn queued_frames_converts_bytes_to_frames() {
    assert_eq!(queued_frames(0), 0);
    assert_eq!(queued_frames(bytes(4800)), 4800);
    assert_eq!(TARGET_FRAMES, 2400);
}

#[test]
fn idle_does_not_queue_silence_and_preserves_stream_tail() {
    let mut tracker = PumpTracker::default();
    let idle = tracker.plan(1, false, bytes(2000));
    assert!(!idle.clear);
    assert_eq!(idle.render_frames, 0);

    let still_idle = tracker.plan(1, false, 0);
    assert!(!still_idle.clear);
    assert_eq!(still_idle.render_frames, 0);
}

#[test]
fn active_audio_tops_up_to_low_target_without_dropping_queue() {
    let mut tracker = PumpTracker::default();
    let first = tracker.plan(1, true, 0);
    assert!(!first.clear);
    assert_eq!(first.render_frames, TARGET_FRAMES);

    let top_up = tracker.plan(1, true, bytes(TARGET_FRAMES - 480));
    assert!(!top_up.clear);
    assert_eq!(top_up.render_frames, 480);

    let full = tracker.plan(1, true, bytes(TARGET_FRAMES + 960));
    assert!(!full.clear);
    assert_eq!(full.render_frames, 0);
}

#[test]
fn engine_switch_clears_old_audio_and_restarts_immediately() {
    let mut tracker = PumpTracker::default();
    tracker.plan(10, true, bytes(100));
    let next_engine = tracker.plan(20, true, bytes(2000));
    assert!(next_engine.clear);
    assert_eq!(next_engine.render_frames, TARGET_FRAMES);

    tracker.plan(20, false, bytes(2000));
    tracker.reset();
    let after_reset = tracker.plan(20, true, bytes(1000));
    assert!(after_reset.clear);
    assert_eq!(after_reset.render_frames, TARGET_FRAMES);
}

#[test]
fn latency_ms_matches_actual_queued_frames_plus_device_buffers() {
    assert_eq!(device_latency_ms(0), 42);
    assert_eq!(device_latency_ms(bytes(TARGET_FRAMES)), 92);
    assert_eq!(device_latency_ms(bytes(2400)), 92);
}

#[test]
fn queued_bytes_not_multiple_of_frame_truncates_partial_sample() {
    assert_eq!(queued_frames(bytes(100) + 3), 100);
    assert_eq!(queued_frames(bytes(1) - 1), 0);
}

#[test]
fn device_latency_adds_two_device_buffers_and_does_not_overflow_on_huge_queues() {
    assert_eq!(DEVICE_FRAMES, 1024);
    assert_eq!(device_latency_ms(bytes(1024)), 64);
    assert_eq!(device_latency_ms(usize::MAX), u32::MAX);
}

#[test]
fn inactive_audio_never_drops_tail_unless_engine_identity_changes() {
    let mut tracker = PumpTracker::default();
    tracker.plan(7, true, bytes(1000));
    let idle_same_engine = tracker.plan(7, false, bytes(1800));
    assert!(!idle_same_engine.clear);
    assert_eq!(idle_same_engine.render_frames, 0);

    let resumed_same_engine = tracker.plan(7, true, bytes(1800));
    assert!(!resumed_same_engine.clear);
    assert_eq!(resumed_same_engine.render_frames, 600);

    let switched_while_idle = tracker.plan(99, false, bytes(1800));
    assert!(switched_while_idle.clear);
    assert_eq!(switched_while_idle.render_frames, 0);

    let still_idle_after_clear = tracker.plan(99, false, 0);
    assert!(
        !still_idle_after_clear.clear,
        "clear must be edge-triggered on identity change"
    );
}

#[test]
fn queue_does_not_overfill_when_already_above_target() {
    let mut tracker = PumpTracker::default();
    let plan = tracker.plan(42, true, bytes(TARGET_FRAMES + 5000));
    assert!(!plan.clear);
    assert_eq!(plan.render_frames, 0);
}

#[test]
fn pump_rate_and_format_constants_match_48khz_stereo_design() {
    assert_eq!(RATE, 48_000);
    assert_eq!(CHANNELS, 2);
    assert_eq!(TARGET_QUEUE_MS, 50);
    assert_eq!(RATE as usize * TARGET_QUEUE_MS as usize / 1000, TARGET_FRAMES);
}

#[test]
fn mixer_quantum_keeps_sound_state_lock_below_one_audio_buffer() {
    const {
        assert!(MIX_QUANTUM_FRAMES < TARGET_FRAMES);
        assert!(MIX_QUANTUM_FRAMES <= DEVICE_FRAMES);
    }
}
