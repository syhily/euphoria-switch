#[test]
fn local_now_reads_system_clock() {
    let Some(now) = yu_engine::host_clock::local_now() else {
        #[cfg(windows)]
        panic!("Windows must be able to read the system local time (save timestamps depend on it)");
        #[cfg(not(windows))]
        return;
    };
    assert!(
        (2000..=2100).contains(&now.year),
        "abnormal local year: {now:?}"
    );
    assert!(
        (1..=12).contains(&now.month),
        "abnormal local month: {now:?}"
    );
    assert!((0..=23).contains(&now.hour), "abnormal local hour: {now:?}");
}
