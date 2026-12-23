#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use euphoria_switch::audio::AudioInner;
use euphoria_switch::audio::pump::PumpTracker;
use euphoria_switch::audio::pump::device_latency_ms;
use euphoria_switch::gamepad::HidAnalogStickState;
use euphoria_switch::gamepad::axis_events;
use euphoria_switch::gamepad::button_transitions;

struct Lcg(u64);

impl Lcg {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

#[test]
fn axis_events_never_panic_and_stay_normalized_for_all_extreme_i32_values() {
    let vals = [
        i32::MIN,
        -65536,
        -32768,
        -8001,
        -8000,
        -7999,
        -1,
        0,
        1,
        7999,
        8000,
        8001,
        32767,
        65536,
        i32::MAX,
    ];
    for &x0 in &vals {
        for &y0 in &vals {
            for &x1 in &[i32::MIN, 0, i32::MAX] {
                for &y1 in &[i32::MIN, 0, i32::MAX] {
                    let out = axis_events(&[
                        HidAnalogStickState { x: x0, y: y0 },
                        HidAnalogStickState { x: x1, y: y1 },
                    ]);
                    assert_eq!(out.len(), 4);
                    for (_, v) in out {
                        assert!(v.is_finite() && (-1.0..=1.0).contains(&v));
                    }
                }
            }
        }
    }
}

#[test]
fn button_transitions_across_random_sequences_match_xor_bitwise_model() {
    let mut rng = Lcg(42);
    let mut prev = 0u64;
    for _ in 0..10_000 {
        let cur = rng.next_u64();
        let events = button_transitions(cur, prev);
        let mut expected = Vec::new();
        for &(slot, mask) in &euphoria_switch::gamepad::PHYSICAL_BUTTONS {
            if mask != 0 && ((cur ^ prev) & mask != 0) {
                expected.push((slot, cur & mask != 0));
            }
        }
        assert_eq!(events, expected);
        prev = cur;
    }
}

#[test]
fn pump_tracker_sustains_active_playback_under_random_consumption() {
    let mut tracker = PumpTracker::default();
    let mut queued_bytes = 0usize;
    let mut rng = Lcg(99);
    let frame_bytes = 4usize;
    for _ in 0..20_000 {
        let consumed = (rng.below(600) as usize) * frame_bytes;
        queued_bytes = queued_bytes.saturating_sub(consumed);
        let action = tracker.plan(1, true, queued_bytes);
        if action.render_frames > 0 {
            queued_bytes += action.render_frames * frame_bytes;
        }
        assert!(queued_bytes <= euphoria_switch::audio::pump::TARGET_FRAMES * frame_bytes + 600 * frame_bytes);
    }
}

#[test]
fn audio_inner_drop_stops_running_thread_and_joins_without_leaking() {
    for round in 0..32 {
        let ticks = Arc::new(AtomicU32::new(0));
        let t2 = ticks.clone();
        let running = Arc::new(AtomicBool::new(true));
        let running_thread = running.clone();
        let handle = thread::spawn(move || {
            while running_thread.load(Ordering::Acquire) {
                t2.fetch_add(1, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(1));
            }
        });
        let inner = AudioInner {
            slot: Default::default(),
            latency_ms: Arc::new(AtomicU32::new(0)),
            running: running.clone(),
            suspended: Arc::new(AtomicBool::new(false)),
            mixer: Mutex::new(Some(handle)),
        };
        assert!(running.load(Ordering::Acquire));
        drop(inner);
        assert!(!running.load(Ordering::Acquire));
        thread::sleep(Duration::from_millis(2));
        let after = ticks.load(Ordering::Relaxed);
        thread::sleep(Duration::from_millis(5));
        assert_eq!(
            ticks.load(Ordering::Relaxed),
            after,
            "round {round}: worker must stop after AudioInner drop"
        );
    }
}

#[test]
fn device_latency_handles_empty_and_max_without_panic() {
    assert_eq!(device_latency_ms(0), 42);
    assert_eq!(device_latency_ms(usize::MAX), u32::MAX);
}
