use std::sync::Arc;
use std::time::Duration;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalPosition;
use winit::dpi::LogicalSize;
use winit::event::ElementState;
use winit::event::Ime;
use winit::event::MouseButton;
use winit::event::WindowEvent;
use winit::event_loop::EventLoop;
use winit::keyboard::KeyCode;
use winit::keyboard::PhysicalKey;
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::Window;
use winit::window::WindowId;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::presenter::WindowPresenter;

use crate::dialog::DialogModel;
use crate::dialog::DialogOutcome;
use crate::dialog::button_rects;
use crate::dialog::hit_test_rect;
use crate::dialog_ui::BUTTON_H;
use crate::dialog_ui::DIALOG_W;
use crate::dialog_ui::INPUT_BOX_H;
use crate::dialog_ui::LINE_H;
use crate::dialog_ui::MARGIN;
use crate::dialog_ui::TITLE_H;
use crate::dialog_ui::dialog_height;
use crate::dialog_ui::render_dialog_rgba;
use crate::present::create_surface_presenter;
use crate::present::create_window_on_loop;
use crate::ui_draw::FontBook;

struct ModalHandler<'a> {
    window_id: WindowId,
    window: Option<Arc<Window>>,
    presenter: Option<WindowPresenter>,
    model: DialogModel,
    fonts: &'a mut FontBook,
    ctx: &'a GpuContext,
    outcome: Option<DialogOutcome>,
    dirty: bool,
    shift_down: bool,
    last_cursor_logical: (f64, f64),
}

impl ModalHandler<'_> {
    fn rects(&self) -> Vec<(u32, u32, u32, u32)> {
        button_rects(
            DIALOG_W,
            dialog_height(&self.model),
            self.model.buttons.len(),
            MARGIN,
            12,
            BUTTON_H,
        )
    }

    fn finish(&mut self, outcome: DialogOutcome) {
        self.outcome = Some(outcome);
        self.presenter = None;
        if let Some(window) = self.window.take() {
            window.set_visible(false);
        }
    }

    fn update_ime_area(&self) {
        let Some(window) = &self.window else {
            return;
        };
        if !self.model.input_enabled {
            return;
        }
        let y = TITLE_H + 8 + self.model.body_lines().len() as u32 * LINE_H + 4;
        window.set_ime_cursor_area(
            LogicalPosition::new(f64::from(MARGIN + 8), f64::from(y)),
            LogicalSize::new(1.0, f64::from(INPUT_BOX_H)),
        );
    }

    fn render_now(&mut self) {
        if self.outcome.is_some() {
            return;
        }
        let (Some(window), Some(presenter)) = (&self.window, &mut self.presenter) else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        presenter.resize(&self.ctx.device, size.width, size.height);
        let rgba = render_dialog_rgba(&self.model, self.fonts, DIALOG_W, dialog_height(&self.model));
        let _ = presenter.present_cpu_rgba(self.ctx, &rgba, DIALOG_W, dialog_height(&self.model));
        self.dirty = false;
    }
}

impl ApplicationHandler for ModalHandler<'_> {
    fn resumed(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {}

    fn window_event(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if id != self.window_id || self.outcome.is_some() {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                let out = self.model.close_outcome();
                self.finish(out);
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.dirty = true;
            }
            WindowEvent::RedrawRequested => {
                self.dirty = true;
                self.render_now();
            }
            WindowEvent::ModifiersChanged(m) => {
                self.shift_down = m.state().shift_key();
            }
            WindowEvent::Ime(ime) => match ime {
                Ime::Commit(text) => {
                    self.model.insert_text(&text);
                    self.dirty = true;
                    self.update_ime_area();
                }
                Ime::Preedit(text, _) => {
                    self.model.set_preedit(text);
                    self.dirty = true;
                }
                _ => {}
            },
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed {
                    return;
                }
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                match code {
                    KeyCode::Escape => {
                        if !self.model.preedit.is_empty() {
                            self.model.set_preedit(String::new());
                            self.dirty = true;
                        } else {
                            let out = self.model.cancel_outcome();
                            self.finish(out);
                        }
                    }
                    KeyCode::Enter | KeyCode::NumpadEnter => {
                        let out = self.model.outcome();
                        self.finish(out);
                    }
                    KeyCode::Tab => {
                        if self.shift_down {
                            self.model.select_prev();
                        } else {
                            self.model.select_next();
                        }
                        self.dirty = true;
                    }
                    KeyCode::ArrowDown => {
                        self.model.select_next();
                        self.dirty = true;
                    }
                    KeyCode::ArrowUp => {
                        self.model.select_prev();
                        self.dirty = true;
                    }
                    KeyCode::ArrowLeft => {
                        if self.model.input_enabled {
                            self.model.move_left();
                        } else {
                            self.model.select_prev();
                        }
                        self.dirty = true;
                    }
                    KeyCode::ArrowRight => {
                        if self.model.input_enabled {
                            self.model.move_right();
                        } else {
                            self.model.select_next();
                        }
                        self.dirty = true;
                    }
                    KeyCode::Home => {
                        if self.model.input_enabled {
                            self.model.move_home();
                        }
                        self.dirty = true;
                    }
                    KeyCode::End => {
                        if self.model.input_enabled {
                            self.model.move_end();
                        }
                        self.dirty = true;
                    }
                    KeyCode::Backspace => {
                        self.model.backspace();
                        self.dirty = true;
                        self.update_ime_area();
                    }
                    KeyCode::Delete => {
                        self.model.delete_forward();
                        self.dirty = true;
                        self.update_ime_area();
                    }
                    _ => {}
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(window) = &self.window {
                    let logical = position.to_logical::<f64>(window.scale_factor());
                    self.last_cursor_logical = (logical.x, logical.y);
                    if let Some(idx) = hit_test_rect(&self.rects(), logical.x, logical.y)
                        && idx != self.model.selected
                    {
                        self.model.selected = idx;
                        self.dirty = true;
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = self.last_cursor_logical;
                if let Some(idx) = hit_test_rect(&self.rects(), x, y) {
                    self.model.selected = idx;
                    let out = self.model.outcome();
                    self.finish(out);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn run_model_dialog(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    parent: Option<&Window>,
    model: DialogModel,
    fonts: &mut FontBook,
) -> DialogOutcome {
    let width = DIALOG_W;
    let height = dialog_height(&model);
    let input_enabled = model.input_enabled;
    let title = if model.caption.is_empty() {
        crate::paths::GAME_TITLE.to_string()
    } else {
        model.caption.clone()
    };
    let attrs = Window::default_attributes()
        .with_title(title)
        .with_inner_size(LogicalSize::new(f64::from(width), f64::from(height)))
        .with_min_inner_size(LogicalSize::new(f64::from(width), f64::from(height)))
        .with_max_inner_size(LogicalSize::new(f64::from(width), f64::from(height)))
        .with_resizable(false);
    let Ok(window) = create_window_on_loop(event_loop, attrs) else {
        return model.close_outcome();
    };
    let window_id = window.id();
    window.set_ime_allowed(input_enabled);
    let physical = window.inner_size();
    let presenter = create_surface_presenter(ctx, &window, (physical.width, physical.height), "linux dialog");

    let mut handler = ModalHandler {
        window_id,
        window: Some(Arc::clone(&window)),
        presenter: presenter.ok(),
        model,
        fonts,
        ctx,
        outcome: None,
        dirty: true,
        shift_down: false,
        last_cursor_logical: (0.0, 0.0),
    };
    handler.update_ime_area();
    handler.render_now();

    while handler.outcome.is_none() {
        let _ = event_loop.pump_app_events(Some(Duration::from_millis(16)), &mut handler);
        if handler.outcome.is_some() {
            break;
        }
        if handler.dirty {
            handler.render_now();
        }
    }

    let fallback = handler.model.close_outcome();
    handler.presenter = None;
    if let Some(w) = handler.window.take() {
        w.set_visible(false);
        drop(w);
    }
    drop(window);
    if let Some(p) = parent {
        p.request_redraw();
    }
    handler.outcome.unwrap_or(fallback)
}
