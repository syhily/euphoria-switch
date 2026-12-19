use std::time::Duration;
use std::time::Instant;

use sdl2::EventPump;
use sdl2::GameControllerSubsystem;
use sdl2::Sdl;
use sdl2::VideoSubsystem;
use sdl2::controller::GameController;
use sdl2::event::Event;
use sdl2::video::Window;
use yu_engine::engine::Engine;

use super::events::SCREEN_HEIGHT;
use super::events::SCREEN_WIDTH;
use super::events::Viewport;
use super::events::translate;
use crate::input::HostAction;
use crate::input::PointerMotion;
use crate::input::YuEvent;
use crate::input::adopt_engine_cursor;
use crate::input::advance_pointer_axis;
use crate::input::apply_axis_event;
use crate::input::button_names;
use crate::input::host_action;
use crate::input::pad_button_code;
use crate::input::wheel_button;
use crate::input::wheel_direction;
use crate::sdl::config_visible;
use crate::sdl::sync_cursor_state;

const MAX_CONTROLLERS: usize = 8;
const EVENT_CAPACITY: usize = 32;

// devkitPro's SDL2 Switch port exposes eight joysticks named "Switch Controller" and maps them
// Xbox-style (a:b1,b:b0,x:b3,y:b2). The GUID below is the one it derives from that name; this
// mapping follows the printed Nintendo labels instead, so `pad_button_code` keeps addressing the
// physical buttons.
const SWITCH_CONTROLLER_MAPPING: &str = "000038f853776974636820436f6e7400,Switch Controller,a:b0,b:b1,back:b11,dpdown:b15,dpleft:b12,dpright:b14,dpup:b13,leftshoulder:b6,leftstick:b4,lefttrigger:b8,leftx:a0,lefty:a1,rightshoulder:b7,rightstick:b5,righttrigger:b9,rightx:a2,righty:a3,start:b10,x:b2,y:b3,";

pub struct Display {
    controllers: Vec<GameController>,
    game_controllers: GameControllerSubsystem,
    _window: Window,
    _video: VideoSubsystem,
    event_pump: EventPump,
    sdl: Sdl,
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
    pointer_updated: Instant,
    cancel_pending: bool,
}

impl Display {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        let sdl = sdl2::init()?;
        let video = sdl.video()?;
        let window = video
            .window("euphoria", SCREEN_WIDTH, SCREEN_HEIGHT)
            .opengl()
            .build()
            .map_err(|error| error.to_string())?;
        let game_controllers = sdl.game_controller()?;
        game_controllers
            .add_mapping(SWITCH_CONTROLLER_MAPPING)
            .map_err(|error| error.to_string())?;
        let mut controllers = Vec::new();
        for index in 0..game_controllers.num_joysticks()? {
            if controllers.len() == MAX_CONTROLLERS {
                break;
            }
            if let Ok(controller) = game_controllers.open(index) {
                controllers.push(controller);
            }
        }
        let event_pump = sdl.event_pump()?;
        Ok(Self {
            controllers,
            game_controllers,
            _window: window,
            _video: video,
            event_pump,
            sdl,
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
            pointer_updated: Instant::now(),
            cancel_pending: false,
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
        let mut events = Vec::with_capacity(EVENT_CAPACITY);
        for event in self.event_pump.poll_iter() {
            match event {
                Event::ControllerDeviceAdded { which, .. } => {
                    if self.controllers.len() < MAX_CONTROLLERS {
                        if let Ok(controller) = self.game_controllers.open(which) {
                            self.controllers.push(controller);
                        }
                    }
                }
                Event::ControllerDeviceRemoved { which, .. } => {
                    self.controllers.retain(|controller| controller.instance_id() != which);
                }
                event => translate(event, &self.viewport, &mut events),
            }
        }
        for event in &events {
            self.dispatch(event, engine);
        }
        self.move_pointer(engine);
        self.update_scroll(engine);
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
            5..=7 => apply_axis_event(&mut self.pointer_stick, &mut self.scroll_y, event),
            _ => {}
        }
    }

    fn handle_button(&mut self, code: u8, value: u8, engine: &mut Engine) {
        if value != 0 {
            if config_visible(engine) {
                if code == 2 {
                    if !self.cancel_pending {
                        self.cancel_pending = true;
                        self.activate(HostAction::CloseConfig, engine);
                    }
                    return;
                }
                if code == 18 {
                    return;
                }
            }
            if let Some(action) = host_action(code) {
                self.activate(action, engine);
                return;
            }
        }
        for button in button_names(code) {
            engine.set_input(button, value != 0);
        }
    }

    fn activate(&mut self, action: HostAction, engine: &mut Engine) {
        let title = engine.script_running("scenario_start.txt");
        let task = if title { "es.IDSubTask" } else { "es.IDBtnTask" };
        let label = if action == HostAction::Config && title {
            action.title_label()
        } else {
            action.label()
        };
        if let Err(error) = engine.call_task_at_label(task, label) {
            log::warn!("game action {action:?} failed: {error}");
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
        if let Some(button) = wheel_button(direction) {
            if now >= self.scroll_repeat {
                engine.set_input(button, true);
                self.scroll_release = Some(button);
                self.scroll_repeat = now + Duration::from_millis(180);
            }
        }
    }
}
