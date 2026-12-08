use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::time::{Duration, Instant};

use yu_engine::engine::Engine;
use yu_render_core::Surface;

static LOADING_ICON: &[u8] = include_bytes!("../../../../switch/loading-keyhole.png");
static LOADING_TEXT: &[u8] = include_bytes!("../../../../switch/loading-text.png");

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
    fn yu_sdl_release_video(ctx: *mut c_void);
    fn yu_sdl_present(
        ctx: *mut c_void,
        rgba: *const u8,
        len: usize,
        pointer_x: f32,
        pointer_y: f32,
    ) -> c_int;
    fn yu_sdl_poll(ctx: *mut c_void, events: *mut YuEvent, capacity: usize) -> usize;
    fn yu_sdl_error() -> *const c_char;
    fn yu_sdl_renderer_name(ctx: *mut c_void) -> *const c_char;
    fn yu_sdl_start_loading(
        ctx: *mut c_void,
        icon: *const u8,
        icon_len: usize,
        text: *const u8,
        text_len: usize,
        text_width: c_int,
        text_height: c_int,
    ) -> c_int;
    fn yu_sdl_stop_loading(ctx: *mut c_void);
    fn yu_sdl_show_error(message: *const c_char);
}

pub struct Display {
    ctx: *mut c_void,
    width: u32,
    height: u32,
    quit: bool,
    cursor: (i64, i64),
    pointer_stick: (f32, f32),
    scroll_y: f32,
    scroll_direction: i8,
    scroll_repeat: Instant,
    scroll_release: Option<&'static str>,
    pointer_updated: Instant,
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
            cursor: ((width / 2) as i64, (height / 2) as i64),
            pointer_stick: (0.0, 0.0),
            scroll_y: 0.0,
            scroll_direction: 0,
            scroll_repeat: Instant::now(),
            scroll_release: None,
            pointer_updated: Instant::now(),
        })
    }

    pub fn start_loading(&mut self) -> Result<(), String> {
        let result = unsafe {
            yu_sdl_start_loading(
                self.ctx,
                LOADING_ICON.as_ptr(),
                LOADING_ICON.len(),
                LOADING_TEXT.as_ptr(),
                LOADING_TEXT.len(),
                131,
                30,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(last_error())
        }
    }

    pub fn stop_loading(&mut self) {
        unsafe { yu_sdl_stop_loading(self.ctx) };
    }

    pub fn release_video(&mut self) {
        unsafe { yu_sdl_release_video(self.ctx) };
    }

    pub fn renderer_name(&self) -> String {
        unsafe { CStr::from_ptr(yu_sdl_renderer_name(self.ctx)) }
            .to_string_lossy()
            .into_owned()
    }

    pub fn cursor_position(&self) -> (i64, i64) {
        self.cursor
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
                5 => self.pointer_stick.0 = event.x,
                6 => self.pointer_stick.1 = event.y,
                7 => self.scroll_y = event.x,
                _ => {}
            }
        }
        self.move_pointer(engine);
        self.update_scroll(engine);
    }

    fn move_pointer(&mut self, engine: &mut Engine) {
        let now = Instant::now();
        let elapsed = now
            .duration_since(self.pointer_updated)
            .as_secs_f32()
            .min(0.1);
        self.pointer_updated = now;
        let speed = 900.0;
        let dx = self.pointer_stick.0 * self.pointer_stick.0.abs() * speed * elapsed;
        let dy = self.pointer_stick.1 * self.pointer_stick.1.abs() * speed * elapsed;
        self.cursor.0 = (self.cursor.0 + dx.round() as i64).clamp(0, self.width as i64 - 1);
        self.cursor.1 = (self.cursor.1 + dy.round() as i64).clamp(0, self.height as i64 - 1);
        engine.set_cursor(self.cursor.0, self.cursor.1);
    }

    fn update_scroll(&mut self, engine: &mut Engine) {
        if let Some(button) = self.scroll_release.take() {
            engine.set_input(button, false);
        }
        let direction = if self.scroll_y < -0.35 {
            -1
        } else if self.scroll_y > 0.35 {
            1
        } else {
            0
        };
        let now = Instant::now();
        if direction != self.scroll_direction {
            self.scroll_direction = direction;
            self.scroll_repeat = now;
        }
        if direction != 0 && now >= self.scroll_repeat {
            let button = if direction < 0 { "MOUSE_U" } else { "MOUSE_D" };
            engine.set_input(button, true);
            self.scroll_release = Some(button);
            self.scroll_repeat = now + Duration::from_millis(180);
        }
    }

    pub fn present(&mut self, surface: &Surface) -> Result<(), String> {
        if surface.width != self.width || surface.height != self.height {
            return Err(format!(
                "帧尺寸变化: 当前 {}x{}, 宿主 {}x{}",
                surface.width, surface.height, self.width, self.height
            ));
        }
        let pointer_x = self.cursor.0 as f32 / (self.width - 1) as f32;
        let pointer_y = self.cursor.1 as f32 / (self.height - 1) as f32;
        let result = unsafe {
            yu_sdl_present(
                self.ctx,
                surface.rgba.as_ptr(),
                surface.rgba.len(),
                pointer_x,
                pointer_y,
            )
        };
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
        15 => Some("KEY_CTRL"),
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
