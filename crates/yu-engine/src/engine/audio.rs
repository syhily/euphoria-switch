use std::sync::Arc;
use std::sync::Mutex;

use yu_sound::SoundState;

use crate::engine::options::AudioOut;

pub(crate) struct Audio {
    pub(crate) sound: Option<Arc<Mutex<SoundState>>>,

    pub(crate) sound_prewarm: Option<std::thread::JoinHandle<()>>,

    pub(crate) sound_diags: Vec<yu_diag::Diag>,

    pub(crate) audio: Option<Box<dyn AudioOut>>,
}

pub(crate) const SOUND_DIAG_CAP: usize = 8192;

impl Audio {
    pub(crate) fn finish_sound_prewarm(&mut self) {
        if let Some(handle) = self.sound_prewarm.take()
            && handle.join().is_err()
        {
            log::warn!(target: "yu-engine", "sound prewarm thread panicked");
        }
    }
    pub(crate) fn drain_sound_diags(&mut self) {
        if let Some(sound) = &self.sound
            && let Some(mut guard) = yu_sound::SoundState::try_lock(sound)
        {
            let mut fresh = guard.take_diags();
            self.sound_diags.append(&mut fresh);
            if self.sound_diags.len() > SOUND_DIAG_CAP {
                let drop = self.sound_diags.len() / 2;
                self.sound_diags.drain(..drop);
            }
        }
    }
}
