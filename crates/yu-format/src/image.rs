pub mod ycg;
pub mod ydg;

pub const fn extension(code: u8) -> Option<&'static str> {
    match code {
        1 => Some(".png"),
        2 => Some(".bmp"),
        3 => Some(".jpg"),
        4 => Some(".gif"),
        5 => Some(".psb"),
        _ => None,
    }
}
