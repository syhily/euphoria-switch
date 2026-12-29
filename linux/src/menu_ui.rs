use std::sync::Arc;
use std::time::Duration;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalPosition;
use winit::dpi::LogicalSize;
use winit::event::ElementState;
use winit::event::MouseButton;
use winit::event::WindowEvent;
use winit::event_loop::EventLoop;
use winit::keyboard::KeyCode;
use winit::keyboard::PhysicalKey;
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::Window;
use winit::window::WindowId;
use yu_gfx::MenuItemInfo;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::presenter::WindowPresenter;

use crate::present::create_surface_presenter;
use crate::present::create_window_on_loop;
use crate::tray::localized_menu_label;
use crate::ui_draw::Canvas;
use crate::ui_draw::FontBook;
use crate::ui_draw::TextStyle;
use crate::ui_draw::fill_rect;
use crate::ui_draw::stroke_rect;

const ROW_H: u32 = 28;
const MENU_PAD: u32 = 4;
const MIN_MENU_W: u32 = 220;
const MAX_MENU_W: u32 = 520;

struct MenuFrame {
    items: Vec<MenuItemInfo>,
    labels: Vec<String>,
    selected: usize,
}

impl MenuFrame {
    fn new(items: Vec<MenuItemInfo>) -> Self {
        let labels = items
            .iter()
            .map(|i| localized_menu_label(&i.name, &i.id))
            .collect::<Vec<_>>();
        let mut frame = Self {
            items,
            labels,
            selected: 0,
        };
        frame.selected = first_selectable(&frame.items);
        frame
    }

    fn move_sel(&mut self, delta: i32) {
        let count = self.items.len();
        if count == 0 {
            return;
        }
        let mut idx = self.selected;
        for _ in 0..count {
            idx = if delta >= 0 {
                (idx + 1) % count
            } else if idx == 0 {
                count - 1
            } else {
                idx - 1
            };
            let entry = &self.items[idx];
            if !entry.is_separator {
                self.selected = idx;
                return;
            }
        }
    }
}

fn first_selectable(items: &[MenuItemInfo]) -> usize {
    items.iter().position(|i| !i.is_separator).unwrap_or(0)
}

pub fn menu_hit_test(y: f64) -> Option<usize> {
    if y < f64::from(MENU_PAD) {
        return None;
    }
    Some(((y - f64::from(MENU_PAD)) / f64::from(ROW_H)) as usize)
}

fn render_menu_rgba(frame: &MenuFrame, fonts: &mut FontBook, w: u32, h: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    {
        let mut canvas = Canvas { buf: &mut buf, w, h };
        for px in canvas.buf.chunks_exact_mut(4) {
            px[0] = 0x2a;
            px[1] = 0x2c;
            px[2] = 0x32;
            px[3] = 0xff;
        }
        stroke_rect(&mut canvas, 0, 0, w as i32, h as i32, [0x5a, 0x5f, 0x6b]);
        for (idx, entry) in frame.items.iter().enumerate() {
            let y = (MENU_PAD + idx as u32 * ROW_H) as i32;
            if entry.is_separator {
                fill_rect(
                    &mut canvas,
                    8,
                    y + ROW_H as i32 / 2,
                    w as i32 - 16,
                    1,
                    [0x55, 0x59, 0x63],
                );
                continue;
            }
            if idx == frame.selected {
                fill_rect(&mut canvas, 2, y, w as i32 - 4, ROW_H as i32, [0x45, 0x62, 0xa8]);
            }
            let color = if !entry.enabled {
                [0x8c, 0x8c, 0x92]
            } else {
                [0xf2, 0xf2, 0xf5]
            };
            let prefix = if entry.check { "[x] " } else { "" };
            let suffix = if entry.has_children { "  >" } else { "" };
            let text = format!("{prefix}{}{suffix}", frame.labels[idx]);
            fonts.draw_text(
                &mut canvas,
                12,
                y + 20,
                &text,
                TextStyle {
                    px: 16,
                    color,
                    clip_right: w as i32 - 10,
                },
            );
        }
    }
    buf
}

struct MenuHandler<'a> {
    window_id: WindowId,
    window: Option<Arc<Window>>,
    presenter: Option<WindowPresenter>,
    frames: Vec<MenuFrame>,
    children_of: &'a mut dyn FnMut(&[u8]) -> Vec<MenuItemInfo>,
    fonts: &'a mut FontBook,
    ctx: &'a GpuContext,
    selected_code: Option<i64>,
    closed: bool,
    dirty: bool,
    cursor_logical: (f64, f64),
}

impl MenuHandler<'_> {
    fn compute_width(&mut self) -> u32 {
        let mut max_w = MIN_MENU_W as i32;
        if let Some(frame) = self.frames.last_mut() {
            for label in &frame.labels {
                let line = format!("{label}  >");
                let tw = self.fonts.measure_line(&line, 16);
                max_w = max_w.max(tw + 44);
            }
        }
        (max_w as u32).min(MAX_MENU_W)
    }

    fn finish_none(&mut self) {
        self.closed = true;
        self.presenter = None;
        if let Some(w) = self.window.take() {
            w.set_visible(false);
        }
    }

    fn activate_selected(&mut self) {
        let Some(frame) = self.frames.last() else {
            self.finish_none();
            return;
        };
        let Some(entry) = frame.items.get(frame.selected).cloned() else {
            self.finish_none();
            return;
        };
        if !entry.enabled || entry.is_separator {
            return;
        }
        if entry.has_children {
            let children = (self.children_of)(&entry.id);
            if children.is_empty() {
                self.selected_code = Some(entry.code).filter(|c| *c > 0);
                self.closed = self.selected_code.is_some();
            } else {
                self.frames.push(MenuFrame::new(children));
            }
            self.dirty = true;
            return;
        }
        self.selected_code = Some(entry.code).filter(|c| *c > 0);
        self.closed = true;
        self.presenter = None;
        if let Some(w) = self.window.take() {
            w.set_visible(false);
        }
    }

    fn render_now(&mut self, width: u32) {
        if self.closed {
            return;
        }
        let (Some(window), Some(presenter)) = (&self.window, &mut self.presenter) else {
            return;
        };
        let Some(frame) = self.frames.last() else {
            return;
        };
        let h = (frame.items.len() as u32) * ROW_H + MENU_PAD * 2;
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        presenter.resize(&self.ctx.device, size.width, size.height);
        let rgba = render_menu_rgba(frame, self.fonts, width, h.max(ROW_H + MENU_PAD * 2));
        let _ = presenter.present_cpu_rgba(self.ctx, &rgba, width, h.max(ROW_H + MENU_PAD * 2));
        self.dirty = false;
    }
}

impl ApplicationHandler for MenuHandler<'_> {
    fn resumed(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {}

    fn window_event(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if id != self.window_id || self.closed {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.finish_none(),
            WindowEvent::Focused(false) => self.finish_none(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.dirty = true;
            }
            WindowEvent::RedrawRequested => {
                self.dirty = true;
                let w = self.compute_width();
                self.render_now(w);
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(window) = &self.window {
                    let logical = position.to_logical::<f64>(window.scale_factor());
                    self.cursor_logical = (logical.x, logical.y);
                    if let Some(frame) = self.frames.last_mut()
                        && let Some(idx) = menu_hit_test(logical.y)
                        && idx < frame.items.len()
                        && !frame.items[idx].is_separator
                        && frame.selected != idx
                    {
                        frame.selected = idx;
                        self.dirty = true;
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.activate_selected();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed {
                    return;
                }
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                match code {
                    KeyCode::Escape => {
                        if self.frames.len() > 1 {
                            self.frames.pop();
                            self.dirty = true;
                        } else {
                            self.finish_none();
                        }
                    }
                    KeyCode::ArrowUp | KeyCode::KeyW => {
                        if let Some(frame) = self.frames.last_mut() {
                            frame.move_sel(-1);
                            self.dirty = true;
                        }
                    }
                    KeyCode::ArrowDown | KeyCode::KeyS => {
                        if let Some(frame) = self.frames.last_mut() {
                            frame.move_sel(1);
                            self.dirty = true;
                        }
                    }
                    KeyCode::ArrowLeft => {
                        if self.frames.len() > 1 {
                            self.frames.pop();
                            self.dirty = true;
                        }
                    }
                    KeyCode::ArrowRight => {
                        if let Some(frame) = self.frames.last() {
                            let has_child = frame.items.get(frame.selected).is_some_and(|i| i.has_children);
                            if has_child {
                                self.activate_selected();
                            }
                        }
                    }
                    KeyCode::Enter | KeyCode::NumpadEnter => self.activate_selected(),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

pub fn run_menu_popup(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    items: Vec<MenuItemInfo>,
    position: Option<(i32, i32)>,
    children_of: &mut dyn FnMut(&[u8]) -> Vec<MenuItemInfo>,
    fonts: &mut FontBook,
) -> Option<i64> {
    if items.is_empty() {
        return None;
    }
    let mut attrs = Window::default_attributes()
        .with_title("")
        .with_inner_size(LogicalSize::new(f64::from(MIN_MENU_W), 200.0))
        .with_decorations(false)
        .with_resizable(false);
    if let Some((x, y)) = position {
        attrs = attrs.with_position(LogicalPosition::new(f64::from(x), f64::from(y)));
    }
    let Ok(window) = create_window_on_loop(event_loop, attrs) else {
        return None;
    };
    let window_id = window.id();
    let mut handler = MenuHandler {
        window_id,
        window: Some(Arc::clone(&window)),
        presenter: None,
        frames: vec![MenuFrame::new(items)],
        children_of,
        fonts,
        ctx,
        selected_code: None,
        closed: false,
        dirty: true,
        cursor_logical: (0.0, 0.0),
    };
    let width = handler.compute_width();
    let (_, h) = {
        let frame = handler.frames.last();
        let count = frame.map_or(1, |f| f.items.len()) as u32;
        (width, count * ROW_H + MENU_PAD * 2)
    };
    let _ = window.request_inner_size(LogicalSize::new(f64::from(width), f64::from(h)));
    let physical = window.inner_size();
    handler.presenter = create_surface_presenter(ctx, &window, (physical.width, physical.height), "linux menu").ok();
    handler.render_now(width);

    let mut resize_budget = 3u32;
    let mut last_w = width;
    while !handler.closed {
        let _ = event_loop.pump_app_events(Some(Duration::from_millis(16)), &mut handler);
        if handler.closed {
            break;
        }
        let new_w = handler.compute_width();
        if new_w != last_w && resize_budget > 0 {
            resize_budget -= 1;
            last_w = new_w;
            if let Some(w) = &handler.window {
                let cur_h = handler
                    .frames
                    .last()
                    .map_or(100, |f| f.items.len() as u32 * ROW_H + MENU_PAD * 2);
                let _ = w.request_inner_size(LogicalSize::new(f64::from(new_w), f64::from(cur_h)));
            }
            handler.dirty = true;
        }
        if handler.dirty {
            handler.render_now(last_w);
        }
    }

    handler.presenter = None;
    if let Some(w) = handler.window.take() {
        w.set_visible(false);
        drop(w);
    }
    drop(window);
    handler.selected_code
}
