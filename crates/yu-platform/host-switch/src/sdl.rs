use std::ffi::{c_char, c_int, c_void, CStr, CString};

use yu_engine::engine::Engine;
use yu_render_core::Surface;

#[derive(Clone, Copy)]
#[repr(C)]
struct YuEvent {
    kind: u8,
    code: u8,
    value: u8,
    _padding: u8,
    x: f32,
    y: f32,
}

unsafe extern "C" {
    fn yu_sdl_new(width: c_int, height: c_int, out: *mut *mut c_void) -> c_int;
    fn yu_sdl_destroy(ctx: *mut c_void);
    fn yu_sdl_present(ctx: *mut c_void, rgba: *const u8, len: usize) -> c_int;
    fn yu_sdl_poll(ctx: *mut c_void, events: *mut YuEvent, capacity: usize) -> usize;
    fn yu_sdl_error() -> *const c_char;
    fn yu_sdl_renderer_name(ctx: *mut c_void) -> *const c_char;
    fn yu_sdl_show_error(message: *const c_char);
}

pub struct Display {
    ctx: *mut c_void,
    width: u32,
    height: u32,
    quit: bool,
    cursor: (i64, i64),
}

impl Display {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        let mut ctx = std::ptr::null_mut();
        let result = unsafe { yu_sdl_new(width as c_int, height as c_int, &mut ctx) };
        if result != 0 || ctx.is_null() {
            return Err(last_error());
        }
        Ok(Self {
            ctx,
            width,
            height,
            quit: false,
            cursor: (0, 0),
        })
    }

    pub fn renderer_name(&self) -> String {
        unsafe { CStr::from_ptr(yu_sdl_renderer_name(self.ctx)) }
            .to_string_lossy()
            .into_owned()
    }

    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    pub fn poll_events(&mut self, engine: &mut Engine) {
        let mut events = [YuEvent {
            kind: 0,
            code: 0,
            value: 0,
            _padding: 0,
            x: 0.0,
            y: 0.0,
        }; 32];
        let count = unsafe { yu_sdl_poll(self.ctx, events.as_mut_ptr(), events.len()) };
        for event in &events[..count] {
            match event.kind {
                0 => self.quit = true,
                1 => {
                    if let Some(button) = button_name(event.code) {
                        engine.set_input(button, event.value != 0);
                    }
                }
                2 => {
                    self.cursor = (
                        (event.x * (self.width - 1) as f32) as i64,
                        (event.y * (self.height - 1) as f32) as i64,
                    );
                    engine.set_cursor(self.cursor.0, self.cursor.1);
                }
                3 | 4 => {
                    let normalized = ((event.x + 1.0) * 0.5).clamp(0.0, 1.0);
                    if event.kind == 3 {
                        self.cursor.0 = (normalized * (self.width - 1) as f32) as i64;
                    } else {
                        self.cursor.1 = (normalized * (self.height - 1) as f32) as i64;
                    }
                    engine.set_cursor(self.cursor.0, self.cursor.1);
                }
                _ => {}
            }
        }
    }

    pub fn present(&mut self, surface: &Surface) -> Result<(), String> {
        if surface.width != self.width || surface.height != self.height {
            return Err(format!(
                "帧尺寸变化: 当前 {}x{}, 宿主 {}x{}",
                surface.width, surface.height, self.width, self.height
            ));
        }
        let result = unsafe { yu_sdl_present(self.ctx, surface.rgba.as_ptr(), surface.rgba.len()) };
        if result == 0 {
            Ok(())
        } else {
            Err(last_error())
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        unsafe { yu_sdl_destroy(self.ctx) };
    }
}

fn button_name(code: u8) -> Option<&'static str> {
    match code {
        1 | 13 => Some("MOUSE_L"),
        2 | 14 => Some("MOUSE_R"),
        3 => Some("KEY_SPACE"),
        4 => Some("KEY_TAB"),
        5 | 6 => Some("KEY_ESC"),
        7 => Some("KEY_UP"),
        8 => Some("KEY_DOWN"),
        9 => Some("KEY_LEFT"),
        10 => Some("KEY_RIGHT"),
        11 => Some("MOUSE_U"),
        12 => Some("MOUSE_D"),
        _ => None,
    }
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(yu_sdl_error()) }
        .to_string_lossy()
        .into_owned()
}

pub fn show_error(message: &str) {
    let message = CString::new(message.replace('\0', " ")).expect("错误文本");
    unsafe { yu_sdl_show_error(message.as_ptr()) };
}
