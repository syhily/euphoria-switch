use std::path::Path;
use std::process::Command;
use std::process::Stdio;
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
use yu_engine::engine::Engine;
use yu_format::text::TunnelTable;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::presenter::WindowPresenter;
use yu_vm::dialog::DialogRequest;

use crate::dialog::DialogModel;
use crate::dialog::DialogOutcome;
use crate::dialog::button_rects;
use crate::dialog::hit_test_rect;
use crate::present::create_surface_presenter;
use crate::present::create_window_on_loop;
use crate::ui_draw::Canvas;
use crate::ui_draw::FontBook;
use crate::ui_draw::TextStyle;
use crate::ui_draw::approx_advance;
use crate::ui_draw::fill_rect;
use crate::ui_draw::stroke_rect;

const DIALOG_W: u32 = 560;
const MARGIN: u32 = 20;
const BUTTON_H: u32 = 36;
const TITLE_H: u32 = 48;
const LINE_H: u32 = 26;
const BODY_PX: u16 = 18;
const INPUT_BOX_H: u32 = 38;

pub fn picker_commands(start_dir: &Path, title: &str) -> Vec<(String, Vec<String>)> {
    let start = start_dir.to_string_lossy().into_owned();
    let mut zenity_dir = start.clone();
    if !zenity_dir.ends_with('/') {
        zenity_dir.push('/');
    }
    vec![
        (
            "kdialog".to_string(),
            vec![
                "--title".to_string(),
                title.to_string(),
                "--getexistingdirectory".to_string(),
                start,
            ],
        ),
        (
            "zenity".to_string(),
            vec![
                "--file-selection".to_string(),
                "--directory".to_string(),
                "--title".to_string(),
                title.to_string(),
                "--filename".to_string(),
                zenity_dir,
            ],
        ),
    ]
}

pub fn parse_picked_stdout(stdout: &[u8]) -> Option<std::path::PathBuf> {
    let text = String::from_utf8_lossy(stdout);
    let trimmed = text.trim().trim_matches('\0').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(trimmed))
    }
}

pub fn run_picker_commands(commands: &[(String, Vec<String>)]) -> Option<std::path::PathBuf> {
    for (program, args) in commands {
        let result = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        let Ok(out) = result else {
            continue;
        };
        if !out.status.success() {
            return None;
        }
        return parse_picked_stdout(&out.stdout).filter(|p| p.is_dir());
    }
    None
}

pub fn pick_game_folder_dialog(start_dir: &Path, title: &str) -> Option<std::path::PathBuf> {
    run_picker_commands(&picker_commands(start_dir, title))
}

pub fn dialog_height(model: &DialogModel) -> u32 {
    let line_count = model.body_lines().len() as u32;
    let input_h = if model.input_enabled { INPUT_BOX_H + 14 } else { 0 };
    TITLE_H + 8 + line_count * LINE_H + input_h + MARGIN + BUTTON_H + MARGIN
}

pub fn render_dialog_rgba(model: &DialogModel, fonts: &mut FontBook, w: u32, h: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    {
        let mut canvas = Canvas { buf: &mut buf, w, h };
        for px in canvas.buf.chunks_exact_mut(4) {
            px[0] = 0x24;
            px[1] = 0x26;
            px[2] = 0x2b;
            px[3] = 0xff;
        }
        stroke_rect(&mut canvas, 0, 0, w as i32, h as i32, [0x5a, 0x5f, 0x6b]);
        fill_rect(&mut canvas, 1, 1, w as i32 - 2, TITLE_H as i32 - 1, [0x33, 0x36, 0x3e]);

        let caption = if model.caption.is_empty() {
            "Euphoria HD"
        } else {
            model.caption.as_str()
        };
        fonts.draw_text(
            &mut canvas,
            MARGIN as i32,
            (TITLE_H / 2) as i32 + 7,
            caption,
            TextStyle {
                px: 19,
                color: [0xf2, 0xf3, 0xf5],
                clip_right: w as i32 - MARGIN as i32,
            },
        );

        let mut y = TITLE_H as i32 + 10;
        for line in model.body_lines() {
            fonts.draw_text(
                &mut canvas,
                MARGIN as i32,
                y + 19,
                line,
                TextStyle {
                    px: BODY_PX,
                    color: [0xe8, 0xe8, 0xec],
                    clip_right: w as i32 - MARGIN as i32,
                },
            );
            y += LINE_H as i32;
        }

        if model.input_enabled {
            let box_x = MARGIN as i32;
            let box_w = (w - MARGIN * 2) as i32;
            let box_h = INPUT_BOX_H as i32;
            let box_y = y + 4;
            fill_rect(&mut canvas, box_x, box_y, box_w, box_h, [0xf7, 0xf7, 0xf8]);
            stroke_rect(&mut canvas, box_x, box_y, box_w, box_h, [0x6c, 0x82, 0xc8]);

            let inner_left = box_x + 8;
            let inner_right = box_x + box_w - 8;
            let max_inner_w = (inner_right - inner_left).max(10);

            let before = model.input_text.get(..model.cursor).unwrap_or("");
            let after = model.input_text.get(model.cursor..).unwrap_or("");
            let display = format!("{before}{}{after}", model.preedit);

            let mut start_byte = 0usize;
            loop {
                let suffix = display.get(start_byte..).unwrap_or("");
                let sw = fonts.measure_line(suffix, BODY_PX).max(1);
                if sw <= max_inner_w || start_byte >= display.len() {
                    break;
                }
                start_byte += display[start_byte..].chars().next().map_or(1, |c| c.len_utf8());
            }

            let baseline = box_y + (box_h / 2) + 7;
            let cursor_in_suffix = before.len().saturating_sub(start_byte);
            let preedit_end_in_suffix = cursor_in_suffix + model.preedit.len();
            let suffix = display.get(start_byte..).unwrap_or("");

            let pre_b = suffix.get(..cursor_in_suffix.min(suffix.len())).unwrap_or("");
            let pre_mid = suffix
                .get(cursor_in_suffix.min(suffix.len())..preedit_end_in_suffix.min(suffix.len()))
                .unwrap_or("");
            let tail = suffix.get(preedit_end_in_suffix.min(suffix.len())..).unwrap_or("");

            let style_dark = TextStyle {
                px: BODY_PX,
                color: [0x1a, 0x1a, 0x20],
                clip_right: inner_right,
            };
            let x1 = fonts.draw_text(&mut canvas, inner_left, baseline, pre_b, style_dark);
            let x2 = fonts.draw_text(&mut canvas, x1, baseline, pre_mid, style_dark);
            fonts.draw_text(&mut canvas, x2, baseline, tail, style_dark);

            if x2 > x1 {
                fill_rect(&mut canvas, x1, baseline + 2, x2 - x1, 2, [0x2a, 0x4c, 0xa8]);
            }
            fill_rect(&mut canvas, x1, box_y + 6, 2, box_h - 12, [0x1f, 0x36, 0x8a]);
        }

        let rects = button_rects(w, h, model.buttons.len(), MARGIN, 12, BUTTON_H);
        for (idx, (rect, button)) in rects.iter().zip(model.buttons.iter()).enumerate() {
            let (bx, by, bw, bh) = *rect;
            let selected = idx == model.selected;
            fill_rect(
                &mut canvas,
                bx as i32,
                by as i32,
                bw as i32,
                bh as i32,
                if selected {
                    [0x4c, 0x6c, 0xbc]
                } else {
                    [0x3a, 0x3d, 0x44]
                },
            );
            stroke_rect(
                &mut canvas,
                bx as i32,
                by as i32,
                bw as i32,
                bh as i32,
                if selected {
                    [0x8a, 0xa6, 0xec]
                } else {
                    [0x55, 0x59, 0x63]
                },
            );
            let tw = fonts.measure_line(&button.label, 17);
            let tx = (bx as i32 + (bw as i32 - tw) / 2).max(bx as i32 + 4);
            fonts.draw_text(
                &mut canvas,
                tx,
                by as i32 + (bh as i32 / 2) + 6,
                &button.label,
                TextStyle {
                    px: 17,
                    color: [0xff, 0xff, 0xff],
                    clip_right: (bx + bw) as i32 - 4,
                },
            );
        }
    }

    buf
}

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

fn run_model_dialog(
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

pub fn run_modal_dialog(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    parent: Option<&Window>,
    request: &DialogRequest,
    tunnel: Option<&TunnelTable>,
    fonts: &mut FontBook,
) -> DialogOutcome {
    let model = DialogModel::from_request(request, tunnel, DIALOG_W - MARGIN * 2, &|ch| {
        approx_advance(ch, BODY_PX)
    });
    run_model_dialog(event_loop, ctx, parent, model, fonts)
}

pub struct SimpleDialogSpec<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub labels: Vec<String>,
    pub default_index: usize,
    pub cancel_index: usize,
    pub input_default: Option<String>,
}

pub fn run_simple_dialog(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    parent: Option<&Window>,
    spec: SimpleDialogSpec,
    fonts: &mut FontBook,
) -> DialogOutcome {
    let buttons: Vec<crate::dialog::DialogButton> = spec
        .labels
        .into_iter()
        .enumerate()
        .map(|(idx, label)| crate::dialog::DialogButton {
            ordinal: (idx + 1) as u8,
            label,
        })
        .collect();
    if buttons.is_empty() {
        return DialogOutcome { button: 1, text: None };
    }
    let last_idx = buttons.len().saturating_sub(1);
    let default_idx = spec.default_index.min(last_idx);
    let cancel_idx = spec.cancel_index.min(last_idx);
    let default_button = buttons[default_idx].ordinal;
    let cancel_button = buttons[cancel_idx].ordinal;
    let input_enabled = spec.input_default.is_some();
    let input_text = spec.input_default.unwrap_or_default();
    let cursor = input_text.len();
    let body_text =
        crate::dialog::wrap_text(spec.body, DIALOG_W - MARGIN * 2, &|ch| approx_advance(ch, BODY_PX)).join("\n");
    let model = DialogModel {
        id: 0,
        caption: spec.title.to_string(),
        body_text,
        buttons,
        selected: default_idx,
        input_enabled,
        input_limit: 0,
        input_text,
        preedit: String::new(),
        cursor,
        default_button,
        cancel_button,
    };
    run_model_dialog(event_loop, ctx, parent, model, fonts)
}

pub fn answer_engine_dialogs(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    window: &Window,
    engine: &mut Engine,
    fonts: &mut FontBook,
) {
    while let Some(request) = engine.pending_dialogs().first().cloned() {
        let tunnel = engine.text_tunnel();
        let outcome = run_modal_dialog(event_loop, ctx, Some(window), &request, tunnel.as_ref(), fonts);
        let mut text_bytes = outcome
            .text
            .as_deref()
            .and_then(|t| yu_format::codec::encode(t, b"dialog-answer").ok());
        if request.requires_text() && text_bytes.is_none() {
            text_bytes = Some(Vec::new());
        }
        if let Err(error) = engine.answer_dialog(request.id, outcome.button, text_bytes.as_deref()) {
            log::warn!("answer_dialog failed: {error}");
            break;
        }
    }
}
