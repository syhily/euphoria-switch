use yu_vm::HostLocalTime;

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
