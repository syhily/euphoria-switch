use crate::vm::Vm;

impl Vm {
    pub fn with_event_capacity(mut self, cap: usize) -> Self {
        self.event_capacity = cap.max(1);
        self.events.truncate(self.event_capacity);
        self
    }

    pub fn set_command_limit(&mut self, limit: Option<u64>) {
        self.command_limit = limit;
    }

    pub fn set_command_state_recording(&mut self, enabled: bool) {
        self.record_command_state = enabled;
        self.command_state_fingerprint = None;
    }

    pub fn set_graphics_host(&mut self, host: Box<dyn yu_model::event::GraphicsHost>) {
        self.graphics_host = Some(host);
    }

    pub fn take_graphics_host(&mut self) -> Option<Box<dyn yu_model::event::GraphicsHost>> {
        self.graphics_host.take()
    }

    pub fn set_movie_host(&mut self, host: Box<dyn yu_model::event::MovieHost>) {
        self.movie_host = Some(host);
    }

    pub fn take_movie_host(&mut self) -> Option<Box<dyn yu_model::event::MovieHost>> {
        self.movie_host.take()
    }

    pub fn movie_host_mut(&mut self) -> Option<&mut (dyn yu_model::event::MovieHost + 'static)> {
        self.movie_host.as_deref_mut()
    }

    pub fn set_sound_host(&mut self, host: Box<dyn yu_model::event::SoundHost>) {
        self.sound_host = Some(host);
    }

    pub fn set_scriptpos_wire(&mut self, wire: yu_model::scriptpos::ScriptPosWire) {
        self.scriptpos_wire = wire;
    }

    pub fn scriptpos_wire(&self) -> yu_model::scriptpos::ScriptPosWire {
        self.scriptpos_wire
    }

    pub fn take_sound_host(&mut self) -> Option<Box<dyn yu_model::event::SoundHost>> {
        self.sound_host.take()
    }

    pub fn set_save_host(&mut self, host: Box<dyn yu_model::event::SaveHost>) {
        self.save_host = Some(host);
    }

    pub fn install_extension_runtime(&mut self) {
        crate::extensions::install(self);
        crate::extensions::apply_initial_script_statics(self);
    }

    pub fn take_save_host(&mut self) -> Option<Box<dyn yu_model::event::SaveHost>> {
        self.save_host.take()
    }

    pub fn set_registry_host(&mut self, host: Box<dyn yu_model::event::RegistryHost>) {
        self.registry_host = Some(host);
    }

    pub fn set_translation(&mut self, translation: Option<crate::translation::TranslationTable>) {
        self.translation = translation;

        self.compiled.clear();
    }
}
