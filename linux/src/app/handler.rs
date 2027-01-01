use winit::application::ApplicationHandler;
use winit::event::ElementState;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::KeyCode;
use winit::keyboard::PhysicalKey;
use winit::window::WindowId;
use yu_engine::engine::Engine;
use yu_gfx::WindowHostState;
use yu_host::input::HostInputBuffer;

use crate::input;
use crate::window::LinuxWindow;

pub(super) struct GameHandler<'a> {
    pub(super) window_id: WindowId,
    pub(super) window: &'a mut LinuxWindow,
    pub(super) engine: &'a mut Engine,
    pub(super) input_state: &'a mut HostInputBuffer,
    pub(super) alt_down: &'a mut bool,
}

impl GameHandler<'_> {
    fn update_game_cursor(&mut self, lx: f64, ly: f64) {
        let (vw, vh) = self.window.logical_size();
        let vp = self.engine.viewport();
        if let Some(pos) = input::window_point_to_game(lx, ly, vw, vh, vp.width, vp.height) {
            self.input_state.set_cursor(pos);
        }
    }
}

impl ApplicationHandler for GameHandler<'_> {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {
        self.window.state.suspended = false;
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.window.state.suspended = true;
        self.input_state.release_all_held(self.engine);
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if id != self.window_id {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                self.input_state.quit = true;
            }
            WindowEvent::Resized(size) => {
                self.window.state.physical_size = (size.width, size.height);
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.window.state.physical_size = self.window.backing_size();
            }
            WindowEvent::Focused(focused) => {
                self.window.state.focused = focused;
                if !focused {
                    *self.alt_down = false;
                    self.input_state.release_all_held(self.engine);
                }
                self.engine.set_window_host_state(
                    0,
                    WindowHostState {
                        active: Some(focused),
                        ..Default::default()
                    },
                );
            }
            WindowEvent::Occluded(occluded) => {
                self.window.state.occluded = occluded;
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                *self.alt_down = modifiers.state().alt_key();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let pressed = event.state == ElementState::Pressed;
                if code == KeyCode::Enter && pressed && *self.alt_down {
                    self.window.toggle_fullscreen();
                    return;
                }
                if let Some(name) = input::button_name_for_keycode(code) {
                    self.input_state.press_key_filtered(&name, pressed, event.repeat);
                }
            }
            WindowEvent::CursorEntered { .. } => {
                self.window.state.cursor_in_client = true;
            }
            WindowEvent::CursorLeft { .. } => {
                self.window.state.cursor_in_client = false;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.window.scale_factor().max(0.01);
                let lx = position.x / scale;
                let ly = position.y / scale;
                self.window.set_cursor_logical(lx, ly);
                self.update_game_cursor(lx, ly);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (lx, ly) = self.window.cursor_logical();
                self.update_game_cursor(lx, ly);
                if let Some(name) = input::mouse_button_name(button) {
                    self.input_state.update_key_state(name, state.is_pressed());
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = input::wheel_lines(&delta);
                if lines.abs() >= 0.01 {
                    let count = (lines.abs().round() as usize).clamp(1, 6);
                    self.input_state.queue_scroll(lines > 0.0, count);
                }
            }
            _ => {}
        }
    }
}
