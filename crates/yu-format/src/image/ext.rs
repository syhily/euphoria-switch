#[must_use]
pub const fn extension(code: u8, v500: bool) -> Option<&'static str> {
    if v500 {
        match code {
            1 => Some(".bmp"),
            2 => Some(".png"),
            3 => Some(".jpg"),
            4 => Some(".gif"),
            5 => Some(".ydg"),
            6 => Some(".webp"),
            7 => Some(".jxl"),
            8 => Some(".qoi"),
            9 => Some(".avif"),
            _ => None,
        }
    } else {
        match code {
            1 => Some(".png"),
            2 => Some(".bmp"),
            3 => Some(".jpg"),
            4 => Some(".gif"),
            5 => Some(".psb"),
            _ => None,
        }
    }
}
