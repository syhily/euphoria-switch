#[path = "soak/stats.rs"]
mod stats;

use stats::bytes_per_second_to_mib_per_minute;
use stats::linear_slope;
use stats::median;
use stats::percentile;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn percentile_uses_nearest_rank_on_sorted_values() {
    let values = [5.0, 1.0, 3.0, 2.0, 4.0];
    assert!(close(percentile(&values, 0.0), 1.0));
    assert!(close(percentile(&values, 50.0), 3.0));
    assert!(close(percentile(&values, 100.0), 5.0));
    assert!(close(percentile(&values, 90.0), 5.0));
    assert!(close(percentile(&[], 50.0), 0.0));
    assert!(close(median(&[4.0, 1.0, 3.0, 2.0]), 3.0));
}

#[test]
fn linear_slope_returns_bytes_per_second_and_rejects_flat_inputs() {
    let points = [(0.0, 100.0), (10.0, 200.0), (20.0, 300.0), (30.0, 400.0)];
    let slope = linear_slope(&points).expect("slope of a line");
    assert!(close(slope, 10.0));
    assert!(close(
        bytes_per_second_to_mib_per_minute(slope),
        10.0 * 60.0 / 1_048_576.0
    ));
    assert!(linear_slope(&[(1.0, 1.0)]).is_none());
    assert!(linear_slope(&[(1.0, 1.0), (1.0, 2.0)]).is_none());
    let noisy = [(0.0, 0.0), (1.0, 1.0), (2.0, 0.0), (3.0, 1.0)];
    assert!(close(linear_slope(&noisy).expect("noisy slope"), 0.2));
}

#[test]
fn steady_growth_converts_to_mib_per_minute() {
    let mib_per_min = 2.5;
    let bytes_per_sec = mib_per_min * 1_048_576.0 / 60.0;
    assert!(close(bytes_per_second_to_mib_per_minute(bytes_per_sec), mib_per_min));
}
