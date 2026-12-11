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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v500_code_table_swaps_first_two_and_adds_ydg() {
        assert_eq!(extension(1, true), Some(".bmp"));
        assert_eq!(extension(2, true), Some(".png"));
        assert_eq!(extension(5, true), Some(".ydg"));
        assert_eq!(extension(6, true), Some(".webp"));
        assert_eq!(extension(5, false), Some(".psb"));
        assert_eq!(extension(6, false), None);
    }
}
