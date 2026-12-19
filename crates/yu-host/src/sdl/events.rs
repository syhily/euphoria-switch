use sdl2::controller::Axis;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;

use crate::input::YuEvent;
use crate::input::axis_value;
use crate::input::map_coordinate;
use crate::viewport::fit_viewport;

pub(super) const SCREEN_WIDTH: u32 = 1280;
pub(super) const SCREEN_HEIGHT: u32 = 720;

#[derive(Clone, Copy)]
pub(super) struct Viewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Viewport {
    pub(super) fn new(game_width: u32, game_height: u32) -> Self {
        let (x, y, width, height) = fit_viewport(SCREEN_WIDTH, SCREEN_HEIGHT, game_width, game_height);
        Self {
            x: x as i32,
            y: y as i32,
            width: width as i32,
            height: height as i32,
        }
    }

    fn cursor(&self, x: f32, y: f32) -> YuEvent {
        YuEvent::cursor(
            map_coordinate(x * SCREEN_WIDTH as f32, self.x, self.width),
            map_coordinate(y * SCREEN_HEIGHT as f32, self.y, self.height),
        )
    }
}

pub(super) fn translate(event: Event, viewport: &Viewport, out: &mut Vec<YuEvent>) {
    match event {
        Event::Quit { .. } => out.push(YuEvent::quit()),
        Event::ControllerAxisMotion { axis, value, .. } => {
            let kind = match axis {
                Axis::LeftX => 5,
                Axis::LeftY => 6,
                Axis::RightY => 7,
                _ => return,
            };
            out.push(YuEvent::axis(kind, axis_value(value)));
        }
        Event::ControllerButtonDown { button, .. } => {
            out.push(YuEvent::pad_button(button as u8, true));
        }
        Event::ControllerButtonUp { button, .. } => {
            out.push(YuEvent::pad_button(button as u8, false));
        }
        Event::KeyDown { keycode: Some(key), .. } => {
            out.extend(keyboard_code(key).map(|code| YuEvent::button(code, true)))
        }
        Event::KeyUp { keycode: Some(key), .. } => {
            out.extend(keyboard_code(key).map(|code| YuEvent::button(code, false)))
        }
        Event::MouseMotion { x, y, .. } => {
            out.push(viewport.cursor(x as f32 / SCREEN_WIDTH as f32, y as f32 / SCREEN_HEIGHT as f32))
        }
        Event::MouseButtonDown { mouse_btn, .. } => {
            out.extend(mouse_code(mouse_btn).map(|code| YuEvent::button(code, true)));
        }
        Event::MouseButtonUp { mouse_btn, .. } => {
            out.extend(mouse_code(mouse_btn).map(|code| YuEvent::button(code, false)));
        }
        Event::FingerDown { x, y, .. } => {
            out.push(viewport.cursor(x, y));
            out.push(YuEvent::button(13, true));
        }
        Event::FingerMotion { x, y, .. } => out.push(viewport.cursor(x, y)),
        Event::FingerUp { x, y, .. } => {
            out.push(viewport.cursor(x, y));
            out.push(YuEvent::button(13, false));
        }
        _ => {}
    }
}

fn keyboard_code(key: Keycode) -> Option<u8> {
    match key {
        Keycode::RETURN | Keycode::SPACE => Some(13),
        Keycode::ESCAPE => Some(14),
        Keycode::LCTRL | Keycode::RCTRL => Some(15),
        Keycode::UP => Some(7),
        Keycode::DOWN => Some(8),
        Keycode::LEFT => Some(9),
        Keycode::RIGHT => Some(10),
        _ => None,
    }
}

fn mouse_code(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(13),
        MouseButton::Right => Some(14),
        _ => None,
    }
}
