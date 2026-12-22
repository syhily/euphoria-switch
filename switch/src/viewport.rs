#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Viewport {
    pub fn new(screen_w: u32, screen_h: u32, game_width: u32, game_height: u32) -> Self {
        let (x, y, width, height) =
            yu_host::viewport::fit_viewport(screen_w.max(1), screen_h.max(1), game_width, game_height);
        Self {
            x: x.round() as i32,
            y: y.round() as i32,
            width: width.round().max(1.0) as i32,
            height: height.round().max(1.0) as i32,
        }
    }

    pub fn screen_to_game(&self, sx: f32, sy: f32, game_w: u32, game_h: u32) -> Option<(i64, i64)> {
        if self.width <= 0 || self.height <= 0 || game_w == 0 || game_h == 0 {
            return None;
        }
        let x0 = self.x as f32;
        let y0 = self.y as f32;
        let x1 = (self.x + self.width) as f32;
        let y1 = (self.y + self.height) as f32;
        if sx < x0 || sy < y0 || sx >= x1 || sy >= y1 {
            return None;
        }
        let nx = ((sx - x0) / self.width as f32).clamp(0.0, 1.0);
        let ny = ((sy - y0) / self.height as f32).clamp(0.0, 1.0);
        let gx = (nx * (game_w - 1) as f32).round() as i64;
        let gy = (ny * (game_h - 1) as f32).round() as i64;
        Some((gx, gy))
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct TouchStep {
    pub cursor: Option<(i64, i64)>,
    pub click: bool,
    pub release: bool,
}

#[derive(Debug, Default)]
pub struct TouchSession {
    down: bool,
    blocked: bool,
}

impl TouchSession {
    pub fn step(&mut self, touch: Option<(f32, f32)>, screen: (u32, u32), game: (u32, u32)) -> TouchStep {
        let Some((tx, ty)) = touch else {
            let release = self.down;
            self.down = false;
            self.blocked = false;
            return TouchStep {
                cursor: None,
                click: false,
                release,
            };
        };
        let vp = Viewport::new(screen.0, screen.1, game.0, game.1);
        match vp.screen_to_game(tx, ty, game.0, game.1) {
            Some(pos) if !self.blocked => {
                let click = !self.down;
                self.down = true;
                TouchStep {
                    cursor: Some(pos),
                    click,
                    release: false,
                }
            }
            pos => {
                if pos.is_none() {
                    self.blocked = true;
                }
                let release = self.down;
                self.down = false;
                TouchStep {
                    cursor: pos,
                    click: false,
                    release,
                }
            }
        }
    }

    pub fn reset(&mut self) -> bool {
        let release = self.down;
        self.down = false;
        self.blocked = false;
        release
    }
}
