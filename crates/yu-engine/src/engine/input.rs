use std::collections::BTreeSet;

use yu_model::input::InputFrame;
use yu_model::input::InputTimeline;

use crate::engine::Engine;

impl Engine {
    pub fn set_input(&mut self, button: &str, pressed: bool) {
        if pressed {
            self.deferred_release.remove(button);
            if self.held.insert(button.to_string()) {
                self.pressed_for
                    .insert(button.to_string(), self.frame.saturating_add(1));
            }
        } else if let Some(at) = self.pressed_for.get(button).copied() {
            if at >= self.frame.saturating_add(1) {
                self.deferred_release.insert(button.to_string());
                return;
            }
            self.held.remove(button);
            self.pressed_for.remove(button);
        } else {
            self.held.remove(button);
        }
        self.sync_input();
    }

    pub fn set_cursor(&mut self, x: i64, y: i64) {
        self.cursor = (x, y);
        self.sync_input();
    }

    pub fn cursor(&self) -> (i64, i64) {
        self.cursor
    }

    pub fn pulse_input(&mut self, button: &str) {
        self.pulses.insert(button.to_string());
        self.sync_input();
    }

    pub fn release_all_inputs(&mut self) {
        self.held.clear();
        self.pressed_for.clear();
        self.deferred_release.clear();
        self.pulses.clear();
        self.sync_input();
    }

    pub fn input_settings(&self) -> Option<&yu_model::input::InputSettings> {
        self.vm.as_ref().map(|vm| vm.input_settings())
    }

    pub fn input_cursor(&self) -> Option<(i64, i64)> {
        self.vm.as_ref().map(|vm| vm.input().cursor())
    }

    pub fn input_inp(&self, index: i64) -> Option<Result<i64, yu_diag::Diag>> {
        self.vm.as_ref().map(|vm| vm.input().inp(index))
    }

    pub fn input_counter(&self, code: i64) -> Option<i64> {
        self.vm.as_ref().map(|vm| vm.input().counter_code(code))
    }

    pub fn held_buttons(&self) -> Vec<String> {
        self.held.iter().cloned().collect()
    }

    pub(super) fn sync_input(&mut self) {
        write_input_timeline(
            &mut self.timeline,
            self.frame.saturating_add(1),
            &self.held,
            &self.pulses,
            self.cursor,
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
    let mut frame = InputFrame::new(held.iter().cloned()).with_cursor(cursor.0, cursor.1);
    frame.pulses.extend(pulses.iter().cloned());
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
