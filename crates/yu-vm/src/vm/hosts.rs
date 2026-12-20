use crate::vm::Vm;

impl Vm {
    pub fn with_event_capacity(mut self, cap: usize) -> Self {
        self.event_capacity = cap.max(1);
        self.events.truncate(self.event_capacity);
        self
    }

    pub fn set_command_limit(&mut self, limit: Option<u64>) {
        self.command_limit = limit;
        self.exact_command_stop = limit.is_some() && std::env::var_os("EUPHORIA_VM_EXACT_STOP").is_some();
    }

    pub fn set_command_state_recording(&mut self, enabled: bool) {
        if enabled {
            self.store.enable_fingerprint_cache();
        }
        self.record_command_state = enabled;
    }

    pub fn set_compact_command_trace(&mut self, path: Option<&std::path::Path>, excluded_slots: Vec<u16>) {
        if let Some(path) = path {
            let file = std::fs::File::create(path).expect("create compact command trace file");
            self.compact_trace = Some(crate::vm::state::CompactTrace {
                writer: Some(std::io::BufWriter::new(file)),
                chain: [0u8; 32],
                count: 0,
                excluded_slots,
            });
            self.store.enable_fingerprint_cache();
            self.record_command_state = true;
        } else if let Some(mut compact) = self.compact_trace.take() {
            if let Some(mut writer) = compact.writer.take() {
                use std::io::Write;

                let _ = writer.flush();
            }
            self.record_command_state = false;
        }
    }

    pub fn compact_command_trace_summary(&self) -> (u64, String) {
        match &self.compact_trace {
            Some(c) => {
                let hex: String = c.chain.iter().map(|b| format!("{b:02x}")).collect();
                (c.count, hex)
            }
            None => (0, String::new()),
        }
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
