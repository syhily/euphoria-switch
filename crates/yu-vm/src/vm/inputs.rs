use yu_model::input::InputBinding;
use yu_model::input::InputState;

pub struct Inputs {
    pub(crate) input: InputState,

    pub(crate) binding: InputBinding,
}

impl Inputs {
    pub fn input_settings(&self) -> &yu_model::input::InputSettings {
        self.input.settings()
    }
    pub fn input(&self) -> &InputState {
        &self.input
    }
    pub(crate) fn binding(&self) -> &InputBinding {
        &self.binding
    }
    pub(crate) fn input_state_mut(&mut self) -> &mut InputState {
        &mut self.input
    }
    pub fn take_cursor_warp(&mut self) -> Option<(Option<i64>, Option<i64>)> {
        self.input.take_cursor_warp()
    }
}
