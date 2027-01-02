use yu_model::event::VmEvent;

pub struct Hosts {
    pub(crate) graphics_host: Option<Box<dyn yu_model::event::GraphicsHost>>,

    pub(crate) sound_host: Option<Box<dyn yu_model::event::SoundHost>>,

    pub(crate) save_host: Option<Box<dyn yu_model::event::SaveHost>>,

    pub(crate) registry_host: Option<Box<dyn yu_model::event::RegistryHost>>,

    pub(crate) movie_host: Option<Box<dyn yu_model::event::MovieHost>>,
}

impl Hosts {
    pub(crate) fn emit(&mut self, ev: VmEvent) {
        match &ev {
            VmEvent::FrameStart { .. } | VmEvent::FrameEnd { .. } | VmEvent::Text { .. } => {
                if let Some(host) = self.graphics_host.as_mut() {
                    host.apply_event(&ev);
                }
            }
            VmEvent::DomainCall { domain, .. } => {
                if matches!(
                    domain,
                    yu_model::event::Domain::Graphics
                        | yu_model::event::Domain::Window
                        | yu_model::event::Domain::Menu
                        | yu_model::event::Domain::Movie
                        | yu_model::event::Domain::System
                ) && let Some(host) = self.graphics_host.as_mut()
                {
                    host.apply_event(&ev);
                }
                if *domain == yu_model::event::Domain::Sound
                    && let Some(host) = self.sound_host.as_mut()
                {
                    host.apply_event(&ev);
                }
                if matches!(domain, yu_model::event::Domain::Save | yu_model::event::Domain::File)
                    && let Some(host) = self.save_host.as_mut()
                {
                    host.apply_event(&ev);
                }
            }
        }
    }
    pub fn set_movie_host(&mut self, host: Box<dyn yu_model::event::MovieHost>) {
        self.movie_host = Some(host);
    }
    pub fn movie_host_mut(&mut self) -> Option<&mut (dyn yu_model::event::MovieHost + 'static)> {
        self.movie_host.as_deref_mut()
    }
    pub fn movie_bytes(&self) -> usize {
        self.movie_host.as_ref().map_or(0, |host| host.resident_bytes())
    }
    pub fn sound_bytes(&self) -> usize {
        self.sound_host.as_ref().map_or(0, |host| host.resident_bytes())
    }
    pub fn set_sound_host(&mut self, host: Box<dyn yu_model::event::SoundHost>) {
        self.sound_host = Some(host);
    }
    pub fn set_save_host(&mut self, host: Box<dyn yu_model::event::SaveHost>) {
        self.save_host = Some(host);
    }
}
