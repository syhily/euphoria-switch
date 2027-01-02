use crate::vm::Vm;

impl Vm {
    pub fn request_window_close(&mut self) {
        self.settings.set_window_exec("CLOSE", 1);
    }

    pub fn request_window_minimize(&mut self) {
        self.settings.set_window_exec("MIN", 1);
    }
}
