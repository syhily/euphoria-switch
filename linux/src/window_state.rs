#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowStateSnapshot {
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub focused: bool,
    pub occluded: bool,
    pub suspended: bool,
    pub cursor_in_client: bool,
    pub physical_size: (u32, u32),
}

impl Default for WindowStateSnapshot {
    fn default() -> Self {
        Self {
            minimized: false,
            maximized: false,
            fullscreen: false,
            focused: true,
            occluded: false,
            suspended: false,
            cursor_in_client: false,
            physical_size: (1024, 768),
        }
    }
}

impl WindowStateSnapshot {
    pub fn engine_paused(self, background_exec: bool) -> bool {
        (self.minimized || !self.focused || self.suspended) && !background_exec
    }

    pub fn can_present(self) -> bool {
        !self.suspended && self.physical_size.0 > 0 && self.physical_size.1 > 0
    }

    pub fn minimize_mode_effect(mode: i64) -> bool {
        mode != 0
    }
}
