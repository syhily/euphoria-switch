use sdl2::Sdl;
use yu_engine::engine::Engine;

use crate::display_flow::DisplayFlow;
use crate::gpu::NxWindow;
use crate::horizon::InputDevices;

pub struct Display {
    sdl: Sdl,
    input: InputDevices,
    flow: DisplayFlow,
}

impl Display {
    pub fn new(initial_width: u32, initial_height: u32) -> Result<Self, String> {
        let sdl = sdl2::init()?;
        let input = InputDevices::new();
        Ok(Self {
            sdl,
            input,
            flow: DisplayFlow::new(initial_width, initial_height),
        })
    }

    pub fn sdl(&self) -> Sdl {
        self.sdl.clone()
    }

    pub fn cursor_position(&self) -> (i64, i64) {
        self.flow.cursor_position()
    }

    pub fn quit_requested(&self) -> bool {
        self.flow.quit_requested()
    }

    pub fn suspended(&self) -> bool {
        self.flow.suspended()
    }

    pub fn follow_engine_cursor(&mut self, engine_cursor: (i64, i64)) {
        self.flow.follow_engine_cursor(engine_cursor);
    }

    pub fn poll_events(&mut self, engine: &mut Engine) {
        let snapshot = self.input.poll();
        self.flow.apply_snapshot(snapshot, NxWindow::size(), engine);
    }
}
