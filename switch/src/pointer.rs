pub const ENTER_DEADZONE: f32 = 0.14;
pub const RELEASE_DEADZONE: f32 = 0.09;
pub const OUTER_SATURATION: f32 = 0.95;
pub const MIN_SPEED: f32 = 36.0;
pub const MAX_SPEED: f32 = 1350.0;
pub const MAX_DT: f32 = 0.05;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct StickPointer {
    active: bool,
}

impl StickPointer {
    pub fn speed_at(&self, magnitude: f32) -> f32 {
        let span = OUTER_SATURATION - RELEASE_DEADZONE;
        let t = ((magnitude - RELEASE_DEADZONE) / span).clamp(0.0, 1.0);
        MIN_SPEED + (MAX_SPEED - MIN_SPEED) * (0.25 * t + 0.75 * t * t)
    }

    pub fn step(&mut self, stick: (f32, f32), elapsed: f32) -> (f32, f32) {
        let magnitude = (stick.0 * stick.0 + stick.1 * stick.1).sqrt();
        if !magnitude.is_finite() {
            self.active = false;
            return (0.0, 0.0);
        }
        if self.active {
            if magnitude <= RELEASE_DEADZONE {
                self.active = false;
            }
        } else if magnitude >= ENTER_DEADZONE {
            self.active = true;
        }
        if !self.active {
            return (0.0, 0.0);
        }
        let speed = self.speed_at(magnitude);
        let dt = elapsed.clamp(0.0, MAX_DT);
        let scale = speed * dt / magnitude;
        (stick.0 * scale, stick.1 * scale)
    }
}
