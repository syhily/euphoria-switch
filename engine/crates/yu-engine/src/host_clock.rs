use yu_rt::HostLocalTime;

#[cfg(not(target_arch = "wasm32"))]
pub fn local_now() -> Option<HostLocalTime> {
    let now = time::OffsetDateTime::now_local().ok()?;
    HostLocalTime::new(
        now.year() as i64,
        u8::from(now.month()) as i64,
        now.day() as i64,
        now.hour() as i64,
        now.minute() as i64,
        now.second() as i64,
        now.millisecond() as i64,
    )
}

#[cfg(target_arch = "wasm32")]
pub fn local_now() -> Option<HostLocalTime> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_now_reads_system_clock() {
        let Some(now) = super::local_now() else {
            #[cfg(all(windows, not(target_arch = "wasm32")))]
            panic!(
                "Windows must be able to read the system local time (save timestamps depend on it)"
            );
            #[cfg(not(all(windows, not(target_arch = "wasm32"))))]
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
}
