use std::ffi::{c_char, c_int, c_void, CStr};
use std::time::{Duration, Instant};

use yu_engine::engine::Engine;

use crate::input::{apply_axis_event, button_names, host_action, HostAction, YuEvent};

unsafe extern "C" {
    fn yu_sdl_new(width: c_int, height: c_int, out: *mut *mut c_void) -> c_int;
    fn yu_sdl_destroy(ctx: *mut c_void);
    fn yu_sdl_poll(ctx: *mut c_void, events: *mut YuEvent, capacity: usize) -> usize;
    fn yu_sdl_error() -> *const c_char;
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
                    if event.value != 0 {
                        if let Some(action) = host_action(event.code) {
                            self.activate(action, engine);
                            continue;
                        }
                    }
                    for button in button_names(event.code) {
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
                5..=7 => apply_axis_event(&mut self.pointer_stick, &mut self.scroll_y, event),
                _ => {}
            }
        }
        self.move_pointer(engine);
        self.update_scroll(engine);
    }

    fn activate(&mut self, action: HostAction, engine: &mut Engine) {
        let Some((x, y)) = button_center(engine, action) else {
            return;
        };
        self.cursor = (x, y);
        engine.set_cursor(x, y);
        engine.set_input("MOUSE_L", true);
        engine.set_input("MOUSE_L", false);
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
}

fn button_center(engine: &Engine, action: HostAction) -> Option<(i64, i64)> {
    let frame = engine.last_frame()?;
    frame
        .layers
        .iter()
        .filter(|layer| layer.visible && layer.id.as_bytes().ends_with(action.button_id()))
        .max_by_key(|layer| (layer.z, layer.seq))
        .map(|layer| {
            let (width, height) = layer
                .image_size()
                .or_else(|| layer.group_size())
                .map(|size| (size.width, size.height))
                .unwrap_or((1, 1));
            (
                (layer.transform.x + f64::from(width) * 0.5).round() as i64,
                (layer.transform.y + f64::from(height) * 0.5).round() as i64,
            )
        })
}

impl Drop for Display {
    fn drop(&mut self) {
        unsafe { yu_sdl_destroy(self.ctx) };
    }
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(yu_sdl_error()) }
        .to_string_lossy()
        .into_owned()
}
