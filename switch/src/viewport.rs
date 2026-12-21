#[derive(Clone, Copy)]
pub struct Viewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Viewport {
    pub fn new(game_width: u32, game_height: u32) -> Self {
        let (x, y, width, height) = yu_host::viewport::fit_viewport(1280, 720, game_width, game_height);
        Self {
            x: x as i32,
            y: y as i32,
            width: width as i32,
            height: height as i32,
        }
    }
}
