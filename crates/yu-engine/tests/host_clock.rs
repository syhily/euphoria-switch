#![allow(clippy::unwrap_used)]

#[test]
fn local_now_reads_system_clock() {
    let now = yu_engine::host_clock::local_now().expect("host clock must provide wall-clock time on all targets");
    assert!((2000..=2100).contains(&now.year), "abnormal local year: {now:?}");
    assert!((1..=12).contains(&now.month), "abnormal local month: {now:?}");
    assert!((1..=31).contains(&now.day), "abnormal local day: {now:?}");
    assert!((0..=23).contains(&now.hour), "abnormal local hour: {now:?}");
    assert!((0..=59).contains(&now.minute), "abnormal local minute: {now:?}");
    assert!((0..=59).contains(&now.second), "abnormal local second: {now:?}");
}
