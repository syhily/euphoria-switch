use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use yu_sound::SoundState;

#[cfg(target_os = "horizon")]
mod output;
#[cfg(target_os = "horizon")]
pub use output::Audio;

pub type Slot = Arc<Mutex<Option<Arc<Mutex<SoundState>>>>>;

pub struct AudioInner {
    pub slot: Slot,
    pub latency_ms: Arc<AtomicU32>,
    pub running: Arc<AtomicBool>,
    pub mixer: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for AudioInner {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(mixer) = self
            .mixer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            let _ = mixer.join();
        }
    }
}
