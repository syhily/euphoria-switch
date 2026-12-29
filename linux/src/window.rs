use std::sync::Arc;

use winit::dpi::LogicalSize;
use winit::dpi::PhysicalPosition;
use winit::event_loop::EventLoop;
use winit::window::CursorIcon;
use winit::window::Fullscreen;
use winit::window::UserAttentionType;
use winit::window::Window;

use crate::window_state::WindowStateSnapshot;

pub const WINDOW_TITLE: &str = "Euphoria HD";

#[derive(Debug, Clone, PartialEq, Eq)]
enum CursorKey {
    Icon(CursorIcon),

    Custom(u64, u32, u32, u16, u16),
}

pub struct LinuxWindow {
    inner: Arc<Window>,
    pub state: WindowStateSnapshot,
    title: String,
    last_cursor_visible: Option<bool>,
    last_cursor_key: Option<CursorKey>,
    cursor_logical: (f64, f64),
}

impl LinuxWindow {
    pub fn from_arc(inner: Arc<Window>, title: &str) -> Self {
        let physical = inner.inner_size();
        let state = WindowStateSnapshot {
            physical_size: (physical.width, physical.height),
            maximized: inner.is_maximized(),
            fullscreen: inner.fullscreen().is_some(),
            ..WindowStateSnapshot::default()
        };
        Self {
            inner,
            state,
            title: title.to_string(),
            last_cursor_visible: None,
            last_cursor_key: None,
            cursor_logical: (0.0, 0.0),
        }
    }

    pub fn inner(&self) -> &Arc<Window> {
        &self.inner
    }

    pub fn scale_factor(&self) -> f64 {
        self.inner.scale_factor()
    }

    pub fn set_cursor_logical(&mut self, x: f64, y: f64) {
        self.cursor_logical = (x, y);
    }

    pub fn cursor_logical(&self) -> (f64, f64) {
        self.cursor_logical
    }

    pub fn logical_size(&self) -> (f64, f64) {
        let size = self.inner.inner_size();
        let scale = self.scale_factor();
        if scale > 0.0 {
            (size.width as f64 / scale, size.height as f64 / scale)
        } else {
            (size.width as f64, size.height as f64)
        }
    }

    pub fn client_size(&self) -> (u32, u32) {
        let (w, h) = self.logical_size();
        (w.max(1.0).round() as u32, h.max(1.0).round() as u32)
    }

    pub fn backing_size(&self) -> (u32, u32) {
        let size = self.inner.inner_size();
        (size.width, size.height)
    }

    pub fn is_minimized(&self) -> bool {
        self.state.minimized
    }

    pub fn is_maximized(&self) -> bool {
        self.inner.is_maximized()
    }

    pub fn fullscreen_flag(&self) -> bool {
        self.inner.fullscreen().is_some()
    }

    pub fn is_foreground(&self) -> bool {
        self.state.focused
    }

    pub fn cursor_in_client(&self) -> bool {
        self.state.cursor_in_client
    }

    pub fn set_title(&mut self, title: &str) {
        if self.title != title {
            self.inner.set_title(title);
            self.title = title.to_string();
        }
    }

    pub fn window_title(&self) -> &str {
        &self.title
    }

    pub fn set_client_size(&mut self, width: u32, height: u32) {
        let size = LogicalSize::new(f64::from(width.max(16)), f64::from(height.max(16)));
        let _ = self.inner.request_inner_size(size);
    }

    pub fn reset_to_default_size(&mut self) {
        self.set_client_size(1024, 768);
    }

    pub fn set_maximized(&mut self, on: bool) {
        self.inner.set_maximized(on);
        self.state.maximized = on;
    }

    pub fn apply_toggle_maximize(&mut self) {
        let next = !self.is_maximized();
        self.set_maximized(next);
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        if self.fullscreen_flag() != on {
            if on {
                self.inner.set_fullscreen(Some(Fullscreen::Borderless(None)));
            } else {
                self.inner.set_fullscreen(None);
            }
        }
        self.state.fullscreen = on;
    }

    pub fn toggle_fullscreen(&mut self) {
        let next = !self.fullscreen_flag();
        self.set_fullscreen(next);
    }

    pub fn move_to(&mut self, x: i64, y: i64) {
        self.inner.set_outer_position(PhysicalPosition::new(x as i32, y as i32));
    }

    pub fn outer_pos(&self) -> (i64, i64) {
        self.inner
            .outer_position()
            .map_or((0, 0), |p| (i64::from(p.x), i64::from(p.y)))
    }

    pub fn focus_window(&mut self) {
        self.inner.focus_window();
    }

    pub fn flash_window(&mut self, _count: i64, _timeout_ms: i64) {
        self.inner
            .request_user_attention(Some(UserAttentionType::Informational));
    }

    pub fn apply_minimize_mode(&mut self, mode: i64) {
        if mode == 0 {
            self.restore_from_minimize();
        } else {
            self.inner.set_minimized(true);
            self.state.minimized = true;
        }
    }

    pub fn restore_from_minimize(&mut self) {
        self.inner.set_visible(true);
        self.inner.set_minimized(false);
        self.state.minimized = false;
        self.focus_window();
    }

    pub fn update_cursor(
        &mut self,
        event_loop: &mut EventLoop<()>,
        visible: bool,
        kind: i64,
        custom: Option<&(u32, u32, Vec<u8>, u32, u32)>,
        click_state: bool,
    ) {
        if self.last_cursor_visible != Some(visible) {
            self.inner.set_cursor_visible(visible);
            self.last_cursor_visible = Some(visible);
        }
        if let Some((w, h, rgba, hx, hy)) = custom
            && *w > 0
            && *h > 0
            && *w <= 512
            && *h <= 512
            && let (Ok(w16), Ok(h16), Ok(hx16), Ok(hy16)) = (
                u16::try_from(*w),
                u16::try_from(*h),
                u16::try_from((*hx).min(*w - 1)),
                u16::try_from((*hy).min(*h - 1)),
            )
        {
            let hash = rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |acc, b| {
                (acc ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
            });
            let key = CursorKey::Custom(hash, *w, *h, hx16, hy16);
            if self.last_cursor_key.as_ref() != Some(&key)
                && let Some(cursor) =
                    crate::present::create_custom_cursor_on_loop(event_loop, rgba.clone(), w16, h16, hx16, hy16)
            {
                self.inner.set_cursor(cursor);
                self.last_cursor_key = Some(key);
            }
            return;
        }
        let icon = if click_state || kind == 11 {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        };
        let key = CursorKey::Icon(icon);
        if self.last_cursor_key.as_ref() != Some(&key) {
            self.inner.set_cursor(icon);
            self.last_cursor_key = Some(key);
        }
    }

    pub fn force_cursor_visible(&mut self) {
        self.inner.set_cursor_visible(true);
        self.last_cursor_visible = Some(true);
    }

    pub fn cursor_screen_position(&self) -> Option<(i32, i32)> {
        let inner_pos = self.inner.inner_position().ok()?;
        let scale = self.scale_factor();
        let x = inner_pos.x + (self.cursor_logical.0 * scale).round() as i32;
        let y = inner_pos.y + (self.cursor_logical.1 * scale).round() as i32;
        Some((x, y))
    }
}
