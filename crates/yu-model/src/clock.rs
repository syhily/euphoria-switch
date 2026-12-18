#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostLocalTime {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub millisecond: i64,
}

impl HostLocalTime {
    #[must_use]
    pub fn new(
        year: i64,
        month: i64,
        day: i64,
        hour: i64,
        minute: i64,
        second: i64,
        millisecond: i64,
    ) -> Option<Self> {
        if !(1..=12).contains(&month)
            || !(1..=31).contains(&day)
            || !(0..=23).contains(&hour)
            || !(0..=59).contains(&minute)
            || !(0..=59).contains(&second)
            || !(0..=999).contains(&millisecond)
        {
            return None;
        }
        Some(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            millisecond,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HostClock {
    anchor: std::time::Instant,
    base_ms: u32,
}

impl HostClock {
    pub fn new(anchor: std::time::Instant, base_ms: u32) -> Self {
        Self { anchor, base_ms }
    }

    pub fn now_ms(&self) -> u32 {
        let elapsed = std::time::Instant::now()
            .saturating_duration_since(self.anchor)
            .as_millis();
        self.base_ms
            .saturating_add(u32::try_from(elapsed).unwrap_or(u32::MAX))
    }
}
