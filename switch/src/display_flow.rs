use std::time::Duration;
use std::time::Instant;

use yu_engine::engine::Engine;
use yu_gfx::PassTarget;
use yu_host::button::trigger_game_button;
use yu_host::config_visible;
use yu_host::cursor_sync::sync_cursor_state;
use yu_host::input::adopt_engine_cursor;
use yu_host::input::advance_pointer_axis;
use yu_host::input::apply_axis_event;
use yu_host::input::wheel_button;
use yu_host::input::wheel_direction;

use crate::horizon::pad::InputSnapshot;
use crate::input::ButtonAction;
use crate::input::CODE_ENTER;
use crate::input::CODE_PREV_SELECT;
use crate::input::ShortcutGate;
use crate::input::UiFlags;
use crate::input::YuEvent;
use crate::input::button_actions;
use crate::input::pad_button_code;
use crate::input::right_stick_x_direction;
use crate::viewport::TouchSession;

pub struct DisplayFlow {
    width: u32,
    height: u32,
    quit: bool,
    cursor: (i64, i64),
    sent_cursor: Option<(i64, i64)>,
    pointer_subpixel: (f32, f32),
    pointer_stick: (f32, f32),
    motion: SwitchPointerMotion,
    scroll_y: f32,
    scroll_direction: i8,
    scroll_repeat: Instant,
    scroll_release: Option<&'static str>,
    stick_x: f32,
    stick_x_direction: i8,
    pointer_updated: Instant,
    cancel_pending: bool,
    touch: TouchSession,
    suspended: bool,
    b_as_backspace: bool,
    shortcut_gate: ShortcutGate,
}

impl DisplayFlow {
    pub fn new(initial_width: u32, initial_height: u32) -> Self {
        Self {
            width: initial_width,
            height: initial_height,
            quit: false,
            cursor: ((initial_width / 2) as i64, (initial_height / 2) as i64),
            sent_cursor: None,
            pointer_subpixel: (0.0, 0.0),
            pointer_stick: (0.0, 0.0),
            motion: SwitchPointerMotion::default(),
            scroll_y: 0.0,
            scroll_direction: 0,
            scroll_repeat: Instant::now(),
            scroll_release: None,
            stick_x: 0.0,
            stick_x_direction: 0,
            pointer_updated: Instant::now(),
            cancel_pending: false,
            touch: TouchSession::default(),
            suspended: false,
            b_as_backspace: false,
            shortcut_gate: ShortcutGate::default(),
        }
    }

    pub fn cursor_position(&self) -> (i64, i64) {
        self.cursor
    }

    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    pub fn suspended(&self) -> bool {
        self.suspended
    }

    pub fn b_as_backspace(&self) -> bool {
        self.b_as_backspace
    }

    pub fn follow_engine_cursor(&mut self, engine_cursor: (i64, i64)) {
        adopt_engine_cursor(
            &mut self.cursor,
            &mut self.sent_cursor,
            &mut self.pointer_subpixel,
            engine_cursor,
        );
    }

    pub fn apply_snapshot(&mut self, snapshot: InputSnapshot, screen: (u32, u32), engine: &mut Engine) {
        let vp = engine.viewport();
        self.width = vp.width.max(1);
        self.height = vp.height.max(1);

        if self.cancel_pending && engine.ui_screen_state().is_none_or(|s| s.current().is_none()) {
            self.cancel_pending = false;
        }
        if snapshot.quit {
            self.quit = true;
        }
        if snapshot.suspended {
            self.suspended = true;
            self.release_pointer_controls(engine);
            return;
        }
        self.suspended = false;

        let mut events = Vec::with_capacity(snapshot.buttons.len() + snapshot.axes.len() + 4);
        for (button_index, pressed) in snapshot.buttons {
            events.push(YuEvent::pad_button(button_index, pressed));
        }
        for (axis, value) in snapshot.axes {
            events.push(YuEvent::axis(axis, value));
        }
        self.push_touch_events(snapshot.touch, screen, &mut events);
        for event in &events {
            self.dispatch(event, engine);
        }
        self.move_pointer(engine);
        self.update_scroll(engine);
        self.update_stick_x(engine);
    }

    fn push_touch_events(&mut self, touch: Option<(f32, f32)>, screen: (u32, u32), events: &mut Vec<YuEvent>) {
        let step = self.touch.step(touch, screen, (self.width, self.height));
        if let Some((gx, gy)) = step.cursor {
            events.push(YuEvent::cursor(gx as f32, gy as f32));
        }
        if step.click {
            events.push(YuEvent::button(13, true));
        }
        if step.release {
            events.push(YuEvent::button(13, false));
        }
    }

    fn release_pointer_controls(&mut self, engine: &mut Engine) {
        self.pointer_stick = (0.0, 0.0);
        self.scroll_y = 0.0;
        self.scroll_direction = 0;
        self.stick_x = 0.0;
        self.stick_x_direction = 0;
        self.motion = SwitchPointerMotion::default();
        self.pointer_subpixel = (0.0, 0.0);
        self.cancel_pending = false;
        self.b_as_backspace = false;
        if self.touch.reset() {
            engine.set_input("MOUSE_L", false);
        }
        if let Some(button) = self.scroll_release.take() {
            engine.set_input(button, false);
        }
    }

    fn dispatch(&mut self, event: &YuEvent, engine: &mut Engine) {
        match event.kind {
            0 => self.quit = true,
            1 => self.handle_button(event.code, event.value, engine),
            2 => {
                self.cursor = (
                    (event.x.round() as i64).clamp(0, self.width as i64 - 1),
                    (event.y.round() as i64).clamp(0, self.height as i64 - 1),
                );
                self.motion = SwitchPointerMotion::default();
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
        let screen_state = engine.ui_screen_state();
        let screen = screen_state.and_then(|s| s.current());
        let ui = UiFlags {
            base_screen: screen_state.map(|s| s.base()),
            config_visible: screen == Some(yu_vm::screen_state::ScreenKind::Config) || config_visible(engine),
            quick_load_dialog: screen == Some(yu_vm::screen_state::ScreenKind::QuickLoad)
                || screen_layer_contains(engine, b"ES.QLOADCONF.BTN.YES"),
            quick_save_dialog: screen == Some(yu_vm::screen_state::ScreenKind::QuickSave)
                || screen_layer_contains(engine, b"ES.QSAVE.BTN.YES"),
            prev_select_dialog: screen == Some(yu_vm::screen_state::ScreenKind::PrevSelect)
                || screen_layer_contains(engine, b"ES.PREVSELCONF.BTN.YES"),
            help_visible: screen_layer_contains(engine, b"HELP.BG"),
            screen,
        };
        let outcome = button_actions(
            code,
            value != 0,
            ui,
            self.cancel_pending,
            self.b_as_backspace,
            screen_state.map_or_else(
                || engine.script_running("scenario_start.txt"),
                |s| s.base() == yu_vm::screen_state::ScreenKind::Title,
            ),
        );
        self.b_as_backspace = outcome.b_backspace;
        if value != 0 && code == 2 && screen.is_some() && !self.cancel_pending {
            self.cancel_pending = true;
        }
        if screen.is_none() {
            self.cancel_pending = false;
        }
        let has_open_trigger = outcome.iter().any(|action| {
            matches!(
                action,
                ButtonAction::TriggerButton(label) if is_open_action_label(label)
            )
        });
        if has_open_trigger && !self.shortcut_gate.ready(code, Instant::now()) {
            return;
        }
        let mut recorded_open = false;
        for action in outcome.iter() {
            match action {
                ButtonAction::SetInput(name, pressed) => engine.set_input(name, pressed),
                ButtonAction::PulseInput(name) => engine.pulse_input(name),
                ButtonAction::TriggerButton(button) => {
                    if trigger_game_button(engine, button) {
                        if is_open_action_label(button) && !recorded_open {
                            self.shortcut_gate.record(code, Instant::now());
                            recorded_open = true;
                        }
                    } else {
                        log::debug!("game button {} ignored", String::from_utf8_lossy(button));
                    }
                }
            }
        }
    }

    fn move_pointer(&mut self, engine: &mut Engine) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.pointer_updated).as_secs_f32();
        self.pointer_updated = now;
        let dt = elapsed.clamp(1.0 / 240.0, 0.1);
        let (dx, dy) = self.motion.step(self.pointer_stick, dt);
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

fn is_open_action_label(label: &[u8]) -> bool {
    !label.ends_with(b".BACK") && !label.ends_with(b".CLOSE") && !label.ends_with(b".NO")
}

fn screen_layer_contains(engine: &Engine, needle: &[u8]) -> bool {
    engine.last_frame().is_some_and(|frame| {
        frame
            .passes
            .iter()
            .filter(|pass| matches!(pass.target, PassTarget::Screen))
            .flat_map(|pass| &pass.ops)
            .any(|op| match op {
                yu_gfx::Op::Layer(layer) => {
                    layer.visible
                        && layer.alpha > 0
                        && layer.transform.x > -500.0
                        && layer.transform.x < 4000.0
                        && layer.transform.y > -500.0
                        && layer.transform.y < 4000.0
                        && layer.id.as_bytes().windows(needle.len()).any(|w| w == needle)
                }
                _ => false,
            })
    })
}

pub struct SwitchPointerMotion {
    previous: (f32, f32),
    held: f32,
}

impl Default for SwitchPointerMotion {
    fn default() -> Self {
        Self {
            previous: (0.0, 0.0),
            held: 0.0,
        }
    }
}

impl SwitchPointerMotion {
    pub fn step(&mut self, stick: (f32, f32), elapsed: f32) -> (f32, f32) {
        if stick.0 * self.previous.0 + stick.1 * self.previous.1 <= 0.0 {
            self.held = 0.0;
        }
        self.previous = stick;
        let dt = elapsed.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return (0.0, 0.0);
        }
        let t = ((self.held + dt * 0.5) / 0.12).clamp(0.0, 1.0);
        self.held = (self.held + dt).min(0.12);
        let ramp = t * t * (3.0 - 2.0 * t);
        pointer_switch_velocity(stick, dt, ramp)
    }
}

pub fn pointer_switch_velocity(stick: (f32, f32), elapsed: f32, ramp: f32) -> (f32, f32) {
    let length = stick.0.hypot(stick.1);
    if length <= 0.0 {
        return (0.0, 0.0);
    }
    let curve = length.min(1.0);
    let response = 0.6 * curve + 0.4 * curve * curve;
    let speed = 1500.0 * response * (0.75 + 0.25 * ramp.clamp(0.0, 1.0));
    let scale = speed * elapsed / length;
    (stick.0 * scale, stick.1 * scale)
}
