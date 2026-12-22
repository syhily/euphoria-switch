use std::time::Duration;
use std::time::Instant;

use sdl2::Sdl;
use yu_engine::engine::Engine;
use yu_host::config_visible;
use yu_host::cursor_sync::sync_cursor_state;
use yu_host::input::PointerMotion;
use yu_host::input::adopt_engine_cursor;
use yu_host::input::advance_pointer_axis;
use yu_host::input::apply_axis_event;
use yu_host::input::map_coordinate;
use yu_host::input::wheel_button;
use yu_host::input::wheel_direction;

use crate::horizon::InputDevices;
use crate::input::ButtonAction;
use crate::input::CODE_ENTER;
use crate::input::CODE_PREV_SELECT;
use crate::input::UiFlags;
use crate::input::YuEvent;
use crate::input::button_actions;
use crate::input::pad_button_code;
use crate::input::right_stick_x_direction;
use crate::viewport::Viewport;

pub struct Display {
    sdl: Sdl,
    input: InputDevices,
    viewport: Viewport,
    width: u32,
    height: u32,
    quit: bool,
    cursor: (i64, i64),
    sent_cursor: Option<(i64, i64)>,
    pointer_subpixel: (f32, f32),
    pointer_stick: (f32, f32),
    motion: PointerMotion,
    scroll_y: f32,
    scroll_direction: i8,
    scroll_repeat: Instant,
    scroll_release: Option<&'static str>,
    stick_x: f32,
    stick_x_direction: i8,
    pointer_updated: Instant,
    cancel_pending: bool,
    touch_down: bool,
    b_as_backspace: bool,
}

impl Display {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        let sdl = sdl2::init()?;
        let input = InputDevices::new();
        Ok(Self {
            sdl,
            input,
            viewport: Viewport::new(width, height),
            width,
            height,
            quit: false,
            cursor: ((width / 2) as i64, (height / 2) as i64),
            sent_cursor: None,
            pointer_subpixel: (0.0, 0.0),
            pointer_stick: (0.0, 0.0),
            motion: PointerMotion::default(),
            scroll_y: 0.0,
            scroll_direction: 0,
            scroll_repeat: Instant::now(),
            scroll_release: None,
            stick_x: 0.0,
            stick_x_direction: 0,
            pointer_updated: Instant::now(),
            cancel_pending: false,
            touch_down: false,
            b_as_backspace: false,
        })
    }

    pub fn sdl(&self) -> Sdl {
        self.sdl.clone()
    }

    pub fn cursor_position(&self) -> (i64, i64) {
        self.cursor
    }

    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    pub fn follow_engine_cursor(&mut self, engine_cursor: (i64, i64)) {
        adopt_engine_cursor(
            &mut self.cursor,
            &mut self.sent_cursor,
            &mut self.pointer_subpixel,
            engine_cursor,
        );
    }

    pub fn poll_events(&mut self, engine: &mut Engine) {
        if self.cancel_pending && !config_visible(engine) {
            self.cancel_pending = false;
        }
        let snapshot = self.input.poll();
        let mut events = Vec::with_capacity(snapshot.buttons.len() + snapshot.axes.len() + 4);
        if snapshot.quit {
            events.push(YuEvent::quit());
        }
        for (button_index, pressed) in snapshot.buttons {
            events.push(YuEvent::pad_button(button_index, pressed));
        }
        for (axis, value) in snapshot.axes {
            events.push(YuEvent::axis(axis, value));
        }
        match snapshot.touch {
            Some((tx, ty)) => {
                let nx = map_coordinate(tx, self.viewport.x, self.viewport.width);
                let ny = map_coordinate(ty, self.viewport.y, self.viewport.height);
                events.push(YuEvent::cursor(nx, ny));
                if !self.touch_down {
                    events.push(YuEvent::button(13, true));
                    self.touch_down = true;
                }
            }
            None => {
                if self.touch_down {
                    events.push(YuEvent::button(13, false));
                    self.touch_down = false;
                }
            }
        }
        for event in &events {
            self.dispatch(event, engine);
        }
        self.move_pointer(engine);
        self.update_scroll(engine);
        self.update_stick_x(engine);
    }

    fn dispatch(&mut self, event: &YuEvent, engine: &mut Engine) {
        match event.kind {
            0 => self.quit = true,
            1 => self.handle_button(event.code, event.value, engine),
            2 => {
                self.cursor = (
                    (event.x * (self.width - 1) as f32) as i64,
                    (event.y * (self.height - 1) as f32) as i64,
                );
                self.motion = PointerMotion::default();
                self.pointer_subpixel = (0.0, 0.0);
                self.sync_cursor(engine);
            }
            3 => {
                let code = pad_button_code(event.code);
                if code != 0 {
                    self.handle_button(code, event.value, engine);
                }
            }
            5..=7 => apply_axis_event(&mut self.pointer_stick, &mut self.scroll_y, event.kind, event.x),
            8 => self.stick_x = event.x,
            _ => {}
        }
    }

    fn handle_button(&mut self, code: u8, value: u8, engine: &mut Engine) {
        let ui = UiFlags {
            config_visible: config_visible(engine),
            quick_load_dialog: visible_layer_contains(engine, b"ES.QLOADCONF.BTN.YES"),
            quick_save_dialog: visible_layer_contains(engine, b"ES.QSAVE.BTN.YES"),
            prev_select_dialog: visible_layer_contains(engine, b"ES.PREVSELCONF.BTN.YES"),
            help_visible: visible_layer_contains(engine, b"HELP.BG"),
        };
        let outcome = button_actions(
            code,
            value != 0,
            ui,
            self.cancel_pending,
            self.b_as_backspace,
            engine.script_running("scenario_start.txt"),
        );
        self.b_as_backspace = outcome.b_backspace;
        if value != 0 && code == 2 && ui.config_visible && !self.cancel_pending {
            self.cancel_pending = true;
        }
        for action in outcome.iter() {
            match action {
                ButtonAction::SetInput(name, pressed) => engine.set_input(name, pressed),
                ButtonAction::PulseInput(name) => engine.pulse_input(name),
                ButtonAction::ActivateLabel(label) => {
                    if let Err(error) = engine.call_task_at_label("es.IDBtnTask", label) {
                        log::warn!("game action {label:?} failed: {error}");
                    }
                }
                ButtonAction::ActivateTaskLabel { task, label } => {
                    if let Err(error) = engine.call_task_at_label(task, label) {
                        log::warn!("game action {label:?} on {task} failed: {error}");
                    }
                }
            }
        }
    }

    fn move_pointer(&mut self, engine: &mut Engine) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.pointer_updated).as_secs_f32();
        self.pointer_updated = now;
        let (dx, dy) = self.motion.step(self.pointer_stick, elapsed);
        let (x, carry_x) = advance_pointer_axis(self.cursor.0, self.pointer_subpixel.0, dx, self.width as i64 - 1);
        let (y, carry_y) = advance_pointer_axis(self.cursor.1, self.pointer_subpixel.1, dy, self.height as i64 - 1);
        self.cursor = (x, y);
        self.pointer_subpixel = (carry_x, carry_y);
        self.sync_cursor(engine);
    }

    fn sync_cursor(&mut self, engine: &mut Engine) {
        sync_cursor_state(self.cursor, &mut self.sent_cursor, engine);
    }

    fn update_scroll(&mut self, engine: &mut Engine) {
        if let Some(button) = self.scroll_release.take() {
            engine.set_input(button, false);
        }
        let direction = wheel_direction(self.scroll_y);
        let now = Instant::now();
        if direction != self.scroll_direction {
            self.scroll_direction = direction;
            self.scroll_repeat = now;
        }
        if let Some(button) = wheel_button(direction)
            && now >= self.scroll_repeat
        {
            engine.set_input(button, true);
            self.scroll_release = Some(button);
            self.scroll_repeat = now + Duration::from_millis(180);
        }
    }

    fn update_stick_x(&mut self, engine: &mut Engine) {
        let direction = right_stick_x_direction(self.scroll_y, self.stick_x);
        if direction != 0 && direction != self.stick_x_direction && !config_visible(engine) {
            self.handle_button(if direction < 0 { CODE_PREV_SELECT } else { CODE_ENTER }, 1, engine);
        }
        self.stick_x_direction = direction;
    }
}

fn visible_layer_contains(engine: &Engine, needle: &[u8]) -> bool {
    engine.last_frame().is_some_and(|frame| {
        frame.layers.iter().any(|layer| {
            layer.visible && layer.alpha > 0 && layer.id.as_bytes().windows(needle.len()).any(|w| w == needle)
        })
    })
}
