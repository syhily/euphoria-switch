use std::time::Duration;

use euphoria_switch::app_flow::FramePacer;
use euphoria_switch::app_flow::HOST_FPS;
use euphoria_switch::app_flow::decide;
use euphoria_switch::app_flow::frame_target;

const TARGET: Duration = Duration::from_nanos(16_666_656);
const US: Duration = Duration::from_micros(1);

#[test]
fn target_period_matches_official_fixed_point_division() {
    assert_eq!(frame_target(60), TARGET);
    assert_eq!(frame_target(30), Duration::from_nanos(33_333_328));
    assert_eq!(frame_target(0), frame_target(1));
    assert_eq!(HOST_FPS, 60);
}

#[test]
fn ahead_frame_sleeps_the_remainder() {
    let half = decide(60, true, TARGET / 2);
    assert!(!half.skip_next);
    assert!(!half.reset);
    assert!(
        half.sleep.abs_diff(TARGET / 2) <= US,
        "half a frame of work sleeps the other half: {:?}",
        half.sleep
    );

    let idle = decide(60, false, Duration::from_millis(2));
    assert!(!idle.skip_next);
    assert!(
        idle.sleep > Duration::from_millis(13) && idle.sleep <= TARGET,
        "{:?}",
        idle.sleep
    );
}

#[test]
fn skip_threshold_is_four_frame_times() {
    for mult in 1..=3u32 {
        let step = decide(60, true, TARGET * mult + US);
        assert!(!step.skip_next, "mult={mult} must not skip");
        assert!(!step.reset);
        assert_eq!(step.sleep, Duration::ZERO);
    }
    let below = decide(60, true, TARGET * 4);
    assert!(!below.skip_next, "one fixed-point unit under 4×target does not skip");
    assert_eq!(below.sleep, Duration::ZERO);
    let at = decide(60, true, TARGET * 4 + 2 * US);
    assert!(
        at.skip_next,
        "elapsed = 4 × target ⇒ excess = 3 × target skips the next present"
    );
    assert!(!at.reset);
    assert!(
        !decide(60, false, TARGET * 4 + 2 * US).skip_next,
        "FPS[SKIP=0] never skips"
    );
}

#[test]
fn excess_at_or_over_250ms_resets_without_skip() {
    let under = decide(60, true, TARGET + Duration::from_millis(250) - US);
    assert!(!under.reset);
    assert!(under.skip_next, "3 ≤ excess/period < 250 ms still skips");
    let exact = decide(60, true, TARGET + Duration::from_millis(250) + US);
    assert!(exact.reset);
    assert!(!exact.skip_next);
    assert_eq!(exact.sleep, Duration::ZERO);
    let huge = decide(60, true, Duration::from_secs(3));
    assert!(huge.reset);
    assert!(!huge.skip_next);
}

#[test]
fn skip_flag_only_affects_the_next_tick_once() {
    let mut pacer = FramePacer::default();
    assert!(!pacer.pending_skip());
    let slow = pacer.finish_frame(60, true, TARGET * 4 + 2 * US);
    assert!(slow.skip_next);
    assert!(pacer.pending_skip());
    assert!(pacer.take_skip(), "the next tick consumes the skip");
    assert!(!pacer.take_skip(), "the tick after that presents again");
    assert!(!pacer.pending_skip());

    let fast = pacer.finish_frame(60, true, TARGET / 4);
    assert!(!fast.skip_next);
    assert!(!pacer.pending_skip());
    assert!(fast.sleep > Duration::ZERO);
}

#[test]
fn suspension_clears_a_stale_skip() {
    let mut pacer = FramePacer::default();
    pacer.finish_frame(60, true, TARGET * 5);
    assert!(pacer.pending_skip());
    pacer.clear_pending();
    assert!(!pacer.pending_skip());
    assert!(!pacer.take_skip());
}
