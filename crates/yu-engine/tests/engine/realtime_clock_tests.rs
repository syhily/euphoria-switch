use std::time::{Duration, Instant};
use yu_engine::engine::RealtimeClock;

#[test]
fn long_gap_advances_full_wall_time() {
    let t0 = Instant::now();
    let mut clock = RealtimeClock::new(t0);
    let (now_ms, delta_ms, dropped_ms) = clock.advance(t0 + Duration::from_millis(700));
    assert_eq!((now_ms, delta_ms, dropped_ms), (700, 700, 0));
    assert_eq!(clock.dropped_total_ms, 0);
}

#[test]
fn explicit_cap_is_counted_not_silent() {
    let t0 = Instant::now();
    let mut clock = RealtimeClock::new(t0);
    clock.cap_ms = Some(500);
    let (now_ms, delta_ms, dropped_ms) = clock.advance(t0 + Duration::from_millis(700));
    assert_eq!((now_ms, delta_ms, dropped_ms), (500, 500, 200));
    assert_eq!(clock.dropped_total_ms, 200);
    assert_eq!(clock.dropped_frames, 1);
}

#[test]
fn clearing_cap_restores_lossless_clock() {
    let t0 = Instant::now();
    let mut clock = RealtimeClock::new(t0);
    clock.cap_ms = Some(500);
    clock.advance(t0 + Duration::from_millis(700));
    clock.cap_ms = None;
    let (now_ms, delta_ms, dropped_ms) = clock.advance(t0 + Duration::from_millis(1400));
    assert_eq!((now_ms, delta_ms, dropped_ms), (1200, 700, 0));
    assert_eq!(
        clock.dropped_total_ms, 200,
        "no new drops once the cap is cleared"
    );
}

#[test]
fn pause_reset_discards_without_rewinding() {
    let t0 = Instant::now();
    let mut clock = RealtimeClock::new(t0);
    let (before, ..) = clock.advance(t0 + Duration::from_millis(100));
    assert_eq!(before, 100);

    clock.reset(t0 + Duration::from_secs(5));
    let (after, delta_ms, _) =
        clock.advance(t0 + Duration::from_secs(5) + Duration::from_millis(16));
    assert_eq!(after, 116);
    assert_eq!(delta_ms, 16);
}

#[test]
fn sixty_hz_microseconds_average_to_one_second() {
    let t0 = Instant::now();
    let mut clock = RealtimeClock::new(t0);
    let mut sum = 0u32;
    for i in 1..=60u32 {
        let (_, delta_ms, _) = clock.advance(t0 + Duration::from_micros(16_667 * u64::from(i)));
        sum += delta_ms;
    }
    assert_eq!(clock.last_ms, 1000, "60×16.667ms should round to 1000ms");
    assert_eq!(
        sum, 1000,
        "the sum of per-frame increments must equal the total advance; no lost milliseconds"
    );
}
