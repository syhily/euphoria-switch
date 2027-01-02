use std::collections::BTreeSet;

use yu_model::input::InputFrame;
use yu_model::input::InputTimeline;

use crate::engine::Engine;

impl Engine {
    pub fn set_input(&mut self, button: &str, pressed: bool) {
        if pressed || button.starts_with("MOUSE_") {
            eprintln!("[DEBUG-inp] frame={} set_input({button}, {pressed})", self.frame);
        }
        if pressed {
            self.input.deferred_release.remove(button);
            if self.input.released_for_next.remove(button) {
                self.input.repressed_for_next.insert(button.to_string());
            }
            if self.input.held.insert(button.to_string()) {
                self.input
                    .pressed_for
                    .insert(button.to_string(), self.frame.saturating_add(1));
            }
        } else {
            self.input.released_for_next.insert(button.to_string());
            self.input.repressed_for_next.remove(button);
            if let Some(at) = self.input.pressed_for.get(button).copied() {
                if at >= self.frame.saturating_add(1) {
                    self.input.deferred_release.insert(button.to_string());
                    return;
                }
                self.input.held.remove(button);
                self.input.pressed_for.remove(button);
            } else {
                self.input.held.remove(button);
            }
        }
        self.sync_input();
    }

    pub fn set_cursor(&mut self, x: i64, y: i64) {
        self.input.cursor = (x, y);
        self.sync_input();
    }

    pub fn cursor(&self) -> (i64, i64) {
        self.input.cursor
    }

    pub fn pulse_input(&mut self, button: &str) {
        self.input.pulses.insert(button.to_string());
        self.sync_input();
    }

    pub(crate) fn release_all_inputs(&mut self) {
        self.input.held.clear();
        self.input.pressed_for.clear();
        self.input.deferred_release.clear();
        self.input.pulses.clear();
        self.input.released_for_next.clear();
        self.input.repressed_for_next.clear();
        self.sync_input();
    }

    pub fn input_settings(&self) -> Option<&yu_model::input::InputSettings> {
        self.vm.as_ref().map(|vm| vm.inputs.input_settings())
    }

    pub fn input_counter(&self, code: i64) -> Option<i64> {
        self.vm.as_ref().map(|vm| vm.inputs.input().counter_code(code))
    }

    pub fn input_counter_after_next_tick(&self, button: &str) -> Option<i64> {
        let vm = self.vm.as_ref()?;
        let code = input_button_code(button)?;
        let settings = vm.inputs.input_settings();
        let allowed = match yu_model::input::source_of_code(code) {
            yu_model::input::InputSource::Keyboard => settings.keyboard,
            yu_model::input::InputSource::Mouse => settings.mouse,
            yu_model::input::InputSource::Pad => settings.pad,
        };
        let value = vm.inputs.input().counter_code(i64::from(code));
        if !allowed {
            return Some(value);
        }
        let now_frame = self.input.timeline.effective(self.frame.wrapping_add(1));
        let mut next = yu_model::input::Counter {
            value,
            down: value >= 1,
        };
        next.down = next.down && !now_frame.repressed.contains(button);
        next.step(now_frame.is_pressed(button));
        Some(next.value)
    }

    pub fn input_count(&self, button: &str) -> Option<i64> {
        self.vm.as_ref().map(|vm| vm.inputs.input().count(button))
    }

    pub(super) fn sync_input(&mut self) {
        write_input_timeline_inner(
            &mut self.input.timeline,
            self.frame.saturating_add(1),
            &self.input.held,
            &self.input.pulses,
            &self.input.repressed_for_next,
            self.input.cursor,
        );
    }
}

pub fn write_input_timeline(
    timeline: &mut InputTimeline,
    next: u64,
    held: &BTreeSet<String>,
    pulses: &BTreeSet<String>,
    cursor: (i64, i64),
) {
    write_input_timeline_inner(timeline, next, held, pulses, &BTreeSet::new(), cursor);
}

fn write_input_timeline_inner(
    timeline: &mut InputTimeline,
    next: u64,
    held: &BTreeSet<String>,
    pulses: &BTreeSet<String>,
    repressed: &BTreeSet<String>,
    cursor: (i64, i64),
) {
    let mut frame = InputFrame::new(held.iter().cloned()).with_cursor(cursor.0, cursor.1);
    frame.pulses.extend(pulses.iter().cloned());
    frame.repressed.extend(repressed.iter().cloned());
    timeline.set(next, frame);
}

pub fn expire_input_pulses(
    pulses: &mut BTreeSet<String>,
    timeline: &mut InputTimeline,
    frame: u64,
    held: &BTreeSet<String>,
    cursor: (i64, i64),
) {
    if pulses.is_empty() {
        return;
    }
    pulses.clear();
    write_input_timeline(timeline, frame.saturating_add(1), held, pulses, cursor);
}

fn input_button_code(button: &str) -> Option<u16> {
    if let Some(rest) = button.strip_prefix("KEY_") {
        yu_model::input::button_code(rest)
    } else if let Some(rest) = button.strip_prefix("MOUSE_") {
        yu_model::input::button_code(&format!("MOUSE_{rest}"))
    } else {
        yu_model::input::button_code(button)
    }
}
