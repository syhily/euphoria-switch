use super::*;

impl Engine {
    pub fn prewarm_sound(&mut self, files: Vec<Vec<u8>>) -> Result<(), String> {
        self.finish_sound_prewarm();
        let Some(sound) = self.sound.as_ref().map(Arc::clone) else {
            return Ok(());
        };
        if files.is_empty() {
            return Ok(());
        }
        let source = self
            .project
            .open_source()
            .map_err(|error| error.to_string())?;
        let probe_opus = self
            .vm
            .as_ref()
            .is_some_and(|vm| vm.semantics().is_v555_family());
        let handle = std::thread::Builder::new()
            .name("yu-sound-prewarm".to_string())
            .spawn(move || {
                let mut worker = SoundState::new(Box::new(VfsSoundLoader { source }));
                worker.set_probe_opus(probe_opus);
                for file in files {
                    let Some(prewarmed) = worker.prewarm_file(&file) else {
                        continue;
                    };
                    sound
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .install_prewarmed(prewarmed);
                }
            })
            .map_err(|error| format!("failed to start sound prewarm: {error}"))?;
        self.sound_prewarm = Some(handle);
        Ok(())
    }

    pub(super) fn finish_sound_prewarm(&mut self) {
        if let Some(handle) = self.sound_prewarm.take() {
            if handle.join().is_err() {
                log::warn!(target: "yu-engine", "sound prewarm thread panicked");
            }
        }
    }

    pub fn attach_audio(&mut self, mut audio: Box<dyn AudioOut>) {
        if let Some(sound) = &self.sound {
            audio.attach(Arc::clone(sound));
        }
        self.audio = Some(audio);
    }

    pub fn take_sound_diags(&mut self) -> Vec<yu_diag::Diag> {
        std::mem::take(&mut self.sound_diags)
    }

    #[must_use]
    pub fn sound_clipped_samples(&self) -> u64 {
        self.sound
            .as_ref()
            .and_then(|sound| sound.lock().ok().map(|state| state.clipped_samples()))
            .unwrap_or(0)
    }

    #[must_use]
    pub fn sound_rt_silence_samples(&self) -> u64 {
        self.sound
            .as_ref()
            .and_then(|sound| sound.lock().ok().map(|state| state.rt_silence_samples()))
            .unwrap_or(0)
    }

    #[must_use]
    pub fn sound_rt_miss_samples(&self) -> u64 {
        self.sound
            .as_ref()
            .and_then(|sound| sound.lock().ok().map(|state| state.rt_miss_samples()))
            .unwrap_or(0)
    }

    pub fn sound_snapshot(&self) -> Vec<yu_sound::state::SoundSnapshot> {
        self.sound
            .as_ref()
            .map(|state| {
                state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .snapshot()
            })
            .unwrap_or_default()
    }

    pub fn sound_layers(&self) -> usize {
        self.sound
            .as_ref()
            .map(|state| {
                state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .layers_len()
            })
            .unwrap_or(0)
    }
}

pub(super) struct VfsSoundLoader {
    pub(super) source: Box<dyn yu_vfs::DataSource>,
}

impl SoundLoader for VfsSoundLoader {
    fn load(&self, name: &[u8]) -> Result<Option<Vec<u8>>, yu_diag::Diag> {
        let key = yu_vfs::LookupKey::new(name, CODEC).map_err(|d| {
            yu_sound::error::recoverable(
                yu_sound::error::code::FILE_READ,
                format!("invalid sound path: {d}"),
            )
        })?;
        if !self.source.exists(&key) {
            return Ok(None);
        }
        self.source.open(&key).map(Some).map_err(|d| {
            yu_sound::error::recoverable(
                yu_sound::error::code::FILE_READ,
                format!("failed to read the sound file: {d}"),
            )
        })
    }
}
