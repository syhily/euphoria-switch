use yu_host::viewport::fit_viewport;

pub const MAX_SCENE_ZOOM: f32 = 4.0;
const PINCH_MIN_SPAN: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Viewport {
    pub fn new(screen_w: u32, screen_h: u32, game_w: u32, game_h: u32) -> Self {
        Self::from_fit(fit_viewport(
            screen_w.max(1),
            screen_h.max(1),
            game_w.max(1),
            game_h.max(1),
        ))
    }

    fn from_fit((x, y, width, height): (f32, f32, f32, f32)) -> Self {
        Self { x, y, width, height }
    }

    pub fn screen_to_game(&self, sx: f32, sy: f32, game_w: u32, game_h: u32) -> Option<(i64, i64)> {
        if self.width <= 0.0 || self.height <= 0.0 || game_w == 0 || game_h == 0 {
            return None;
        }
        if sx < self.x || sy < self.y || sx >= self.x + self.width || sy >= self.y + self.height {
            return None;
        }
        let nx = ((sx - self.x) / self.width).clamp(0.0, 1.0);
        let ny = ((sy - self.y) / self.height).clamp(0.0, 1.0);
        Some((
            (nx * (game_w - 1) as f32).round() as i64,
            (ny * (game_h - 1) as f32).round() as i64,
        ))
    }

    pub fn to_rect(self) -> yu_gfx::ViewportRect {
        yu_gfx::ViewportRect {
            x: f64::from(self.x),
            y: f64::from(self.y),
            width: f64::from(self.width),
            height: f64::from(self.height),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinchZoom {
    pub scale: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

impl PinchZoom {
    pub const FIT: Self = Self {
        scale: 1.0,
        pan_x: 0.0,
        pan_y: 0.0,
    };
}

pub fn zoomed_viewport(output: (u32, u32), game: (u32, u32), zoom: &mut PinchZoom) -> Viewport {
    zoom.scale = if zoom.scale.is_finite() {
        zoom.scale.clamp(1.0, MAX_SCENE_ZOOM)
    } else {
        1.0
    };
    let fit = fit_viewport(output.0.max(1), output.1.max(1), game.0.max(1), game.1.max(1));
    let (width, height) = (fit.2 * zoom.scale, fit.3 * zoom.scale);
    let (x, pan_x) = clamp_axis(output.0 as f32 - width, zoom.pan_x);
    let (y, pan_y) = clamp_axis(output.1 as f32 - height, zoom.pan_y);
    zoom.pan_x = pan_x;
    zoom.pan_y = pan_y;
    Viewport { x, y, width, height }
}

fn clamp_axis(free: f32, pan: f32) -> (f32, f32) {
    if free >= 0.0 {
        (free * 0.5, 0.0)
    } else {
        let limit = -free * 0.5;
        let pan = if pan.is_finite() { pan.clamp(-limit, limit) } else { 0.0 };
        (free * 0.5 + pan, pan)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    distance: f32,
    centroid: (f32, f32),
}

impl Span {
    fn new(a: (f32, f32), b: (f32, f32)) -> Option<Self> {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        if !dx.is_finite() || !dy.is_finite() {
            return None;
        }
        Some(Self {
            distance: dx.hypot(dy),
            centroid: ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5),
        })
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct PinchTracker {
    span: Option<Span>,
}

impl PinchTracker {
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.span.is_some()
    }

    pub fn reset(&mut self) {
        self.span = None;
    }

    pub fn update(
        &mut self,
        zoom: &mut PinchZoom,
        output: (u32, u32),
        game: (u32, u32),
        a: (f32, f32),
        b: (f32, f32),
    ) -> bool {
        let Some(next) = Span::new(a, b) else {
            return false;
        };
        let mut changed = false;
        if let Some(prev) = self.span
            && prev.distance >= PINCH_MIN_SPAN
        {
            let before = zoomed_viewport(output, game, zoom);
            let factor = next.distance / prev.distance;
            let drag = next.centroid != prev.centroid;
            if factor != 1.0 || drag {
                zoom.scale = (zoom.scale * factor).clamp(1.0, MAX_SCENE_ZOOM);
                let fit = fit_viewport(output.0.max(1), output.1.max(1), game.0.max(1), game.1.max(1));
                let (width, height) = (fit.2 * zoom.scale, fit.3 * zoom.scale);
                let anchor = (
                    (prev.centroid.0 - before.x) / before.width,
                    (prev.centroid.1 - before.y) / before.height,
                );
                zoom.pan_x = next.centroid.0 - anchor.0 * width - (output.0 as f32 - width) * 0.5;
                zoom.pan_y = next.centroid.1 - anchor.1 * height - (output.1 as f32 - height) * 0.5;
                zoomed_viewport(output, game, zoom);
                changed = true;
            }
        }
        self.span = Some(next);
        changed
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
    pub fn step(
        &mut self,
        touch: Option<(f32, f32)>,
        gesture: bool,
        game: (u32, u32),
        viewport: Viewport,
    ) -> TouchStep {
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
        if gesture {
            let release = self.down;
            self.down = false;
            self.blocked = true;
            return TouchStep {
                cursor: None,
                click: false,
                release,
            };
        }
        match viewport.screen_to_game(tx, ty, game.0, game.1) {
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
