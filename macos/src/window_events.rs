use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSApplication;
use objc2_app_kit::NSEvent;
use objc2_app_kit::NSEventMask;
use objc2_app_kit::NSEventModifierFlags;
use objc2_app_kit::NSEventType;
use objc2_app_kit::NSScreen;
use objc2_foundation::NSDate;
use objc2_foundation::NSDefaultRunLoopMode;
use objc2_foundation::NSPoint;
use objc2_foundation::NSRect;
use objc2_foundation::NSSize;

use crate::input::vk;
use crate::window::MacWindow;
use crate::window::RawInputEvent;
use crate::window::WindowPoint;
use crate::window_delegate::push_event;

#[repr(C)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
// SAFETY: CoreGraphics C ABI accepts a CGPoint by value and returns a status code.
unsafe extern "C" {
    fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
}

impl MacWindow {
    pub(crate) fn drain_appkit_events(&mut self) {
        let app = NSApplication::sharedApplication(self.mtm);
        loop {
            let event = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&NSDate::distantPast()),
                // SAFETY: NSDefaultRunLoopMode is a valid global NSString constant for the duration of the call.
                unsafe { NSDefaultRunLoopMode },
                true,
            );
            let Some(event) = event else { break };
            if !self.translate_event(&event) {
                app.sendEvent(&event);
            }
        }
    }

    fn translate_event(&mut self, event: &NSEvent) -> bool {
        let kind = event.r#type();
        match kind {
            NSEventType::KeyDown => {
                let keycode = event.keyCode();
                let modifiers = event.modifierFlags();
                let command = modifiers.contains(NSEventModifierFlags::Command);
                if command {
                    return false;
                }
                if self.swallowed_keys.contains(&keycode) {
                    return true;
                }
                let repeat = event.isARepeat();
                push_event(RawInputEvent::Key {
                    keycode,
                    down: true,
                    repeat,
                });
                false
            }
            NSEventType::KeyUp => {
                let keycode = event.keyCode();
                if self.swallowed_keys.remove(&keycode) {
                    return true;
                }
                if event.modifierFlags().contains(NSEventModifierFlags::Command) && keycode == vk::ANSI_Q {
                    return false;
                }
                push_event(RawInputEvent::Key {
                    keycode,
                    down: false,
                    repeat: false,
                });
                false
            }
            NSEventType::FlagsChanged => {
                let keycode = event.keyCode();
                let modifiers = event.modifierFlags();
                if self.swallowed_keys.contains(&keycode) && !modifiers.contains(NSEventModifierFlags::Option) {
                    self.swallowed_keys.remove(&keycode);
                    return true;
                }
                let down = match keycode {
                    vk::CONTROL | vk::RIGHT_CONTROL => modifiers.contains(NSEventModifierFlags::Control),
                    vk::SHIFT | vk::RIGHT_SHIFT => modifiers.contains(NSEventModifierFlags::Shift),
                    vk::OPTION | vk::RIGHT_OPTION => modifiers.contains(NSEventModifierFlags::Option),
                    _ => return false,
                };
                push_event(RawInputEvent::Key {
                    keycode,
                    down,
                    repeat: false,
                });
                true
            }
            NSEventType::LeftMouseDown | NSEventType::LeftMouseUp => {
                let point = self.point_in_view(event);
                push_event(RawInputEvent::MouseButton {
                    button_number: 0,
                    down: kind == NSEventType::LeftMouseDown,
                    point,
                });
                false
            }
            NSEventType::RightMouseDown | NSEventType::RightMouseUp => {
                let point = self.point_in_view(event);
                push_event(RawInputEvent::MouseButton {
                    button_number: 1,
                    down: kind == NSEventType::RightMouseDown,
                    point,
                });
                false
            }
            NSEventType::OtherMouseDown | NSEventType::OtherMouseUp => {
                let point = self.point_in_view(event);
                push_event(RawInputEvent::MouseButton {
                    button_number: event.buttonNumber() as i64,
                    down: kind == NSEventType::OtherMouseDown,
                    point,
                });
                false
            }
            NSEventType::MouseMoved | NSEventType::LeftMouseDragged | NSEventType::RightMouseDragged => {
                let point = self.point_in_view(event);
                if let Some(echo) = self.pending_warp_echo.take()
                    && (echo.x - point.x).abs() <= 1.5
                    && (echo.y_from_top - point.y_from_top).abs() <= 1.5
                {
                    return true;
                }
                self.pending_warp_echo = None;
                push_event(RawInputEvent::MouseMoved { point });
                false
            }
            NSEventType::ScrollWheel => {
                let dy = event.scrollingDeltaY();
                let dy = if dy == 0.0 { event.deltaY() } else { dy };
                if dy != 0.0 {
                    push_event(RawInputEvent::Scroll { delta_y: dy });
                }
                true
            }
            _ => false,
        }
    }

    fn point_in_view(&self, event: &NSEvent) -> WindowPoint {
        match self.window.contentView() {
            Some(view) => {
                let p = view.convertPoint_fromView(event.locationInWindow(), None);
                let b = view.bounds();
                WindowPoint {
                    x: p.x - b.origin.x,
                    y_from_top: b.origin.y + b.size.height - p.y,
                }
            }
            None => {
                let p = event.locationInWindow();
                WindowPoint {
                    x: p.x,
                    y_from_top: -p.y,
                }
            }
        }
    }

    pub fn cursor_in_client(&self) -> bool {
        if !self.window.isVisible() || self.window.isMiniaturized() {
            return false;
        }
        let Some(view) = self.window.contentView() else {
            return false;
        };
        let screen_pt = NSEvent::mouseLocation();
        let win_pt = self
            .window
            .convertRectFromScreen(NSRect::new(screen_pt, NSSize::new(0.0, 0.0)))
            .origin;
        let p = view.convertPoint_fromView(win_pt, None);
        let b = view.bounds();
        p.x >= b.origin.x && p.x < b.origin.x + b.size.width && p.y >= b.origin.y && p.y < b.origin.y + b.size.height
    }

    pub(crate) fn warp_cursor_to_game(&mut self, gx: i64, gy: i64, game_w: u32, game_h: u32) {
        let Some(view) = self.window.contentView() else {
            return;
        };
        let (vw, vh) = (view.bounds().size.width, view.bounds().size.height);
        if vw <= 0.0 || vh <= 0.0 || game_w == 0 || game_h == 0 {
            return;
        }
        let (wx, y_top) = crate::input::game_point_to_window(gx, gy, vw, vh, game_w, game_h);
        let b = view.bounds();
        let local = NSPoint::new(b.origin.x + wx, b.origin.y + vh - y_top);
        // SAFETY: NSView convertPoint:toView:nil converts a view-local point to window base coordinates.
        let win_point = unsafe { msg_send![&*view, convertPoint: local, toView: std::ptr::null_mut::<AnyObject>()] };
        let screen_rect = self
            .window
            .convertRectToScreen(NSRect::new(win_point, NSSize::new(0.0, 0.0)));
        let main_h = NSScreen::mainScreen(self.mtm).map_or(0.0, |s| s.frame().size.height);
        let cg_point = CGPoint {
            x: screen_rect.origin.x,
            y: main_h - screen_rect.origin.y,
        };
        self.pending_warp_echo = Some(WindowPoint {
            x: wx,
            y_from_top: y_top,
        });
        // SAFETY: CoreGraphics accepts an arbitrary CGPoint and does not dereference caller pointers.
        unsafe { CGWarpMouseCursorPosition(cg_point) };
    }
}
