use yu_engine::engine::Engine;

use crate::display_flow::DisplayFlow;
use crate::dk_present::window_size;
use crate::horizon::InputDevices;

pub struct Display {
    input: InputDevices,
    flow: DisplayFlow,
}

impl Display {
    pub fn new(initial_width: u32, initial_height: u32) -> Result<Self, String> {
        let input = InputDevices::new();
        Ok(Self {
            input,
            flow: DisplayFlow::new(initial_width, initial_height),
        })
    }

    #[cfg(target_os = "horizon")]
    #[cfg(target_os = "horizon")]
    pub(crate) fn cursor_position(&self) -> (i64, i64) {
        self.flow.cursor_position()
    }

    #[cfg(target_os = "horizon")]
    #[cfg(target_os = "horizon")]
    pub(crate) fn quit_requested(&self) -> bool {
        self.flow.quit_requested()
    }

    pub fn suspended(&self) -> bool {
        self.flow.suspended()
    }

    #[cfg(target_os = "horizon")]
    #[cfg(target_os = "horizon")]
    pub(crate) fn follow_engine_cursor(&mut self, engine_cursor: (i64, i64)) {
        self.flow.follow_engine_cursor(engine_cursor);
    }

    pub fn poll_events(&mut self, engine: &mut Engine) {
        let snapshot = self.input.poll();
        self.flow.apply_snapshot(snapshot, window_size(), engine);
    }
}
