use crate::vm::Vm;

impl Vm {
    pub fn set_graphics_host(&mut self, host: Box<dyn yu_model::event::GraphicsHost>) {
        self.graphics_host = Some(host);
    }

    pub fn take_graphics_host(&mut self) -> Option<Box<dyn yu_model::event::GraphicsHost>> {
        self.graphics_host.take()
    }

    pub fn set_movie_host(&mut self, host: Box<dyn yu_model::event::MovieHost>) {
        self.movie_host = Some(host);
    }

    pub fn movie_host_mut(&mut self) -> Option<&mut (dyn yu_model::event::MovieHost + 'static)> {
        self.movie_host.as_deref_mut()
    }

    pub fn set_sound_host(&mut self, host: Box<dyn yu_model::event::SoundHost>) {
        self.sound_host = Some(host);
    }

    pub fn take_sound_host(&mut self) -> Option<Box<dyn yu_model::event::SoundHost>> {
        self.sound_host.take()
    }

    pub fn set_save_host(&mut self, host: Box<dyn yu_model::event::SaveHost>) {
        self.save_host = Some(host);
    }

    pub fn set_registry_host(&mut self, host: Box<dyn yu_model::event::RegistryHost>) {
        self.registry_host = Some(host);
    }
}
