use super::*;

impl SoundState {
    pub fn set_external_clock(&mut self, on: bool) {
        self.external_clock = on;
    }

    pub fn external_clock(&self) -> bool {
        self.external_clock
    }

    pub fn set_async_decode(&mut self, on: bool) {
        self.async_decode = on;
    }

    pub fn async_decode(&self) -> bool {
        self.async_decode
    }
}
