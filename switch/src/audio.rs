#[cfg(target_os = "horizon")]
mod output;
pub mod pump;
#[cfg(target_os = "horizon")]
mod queue;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;

#[cfg(target_os = "horizon")]
pub use output::Audio;
use yu_sound::SoundState;

pub type Slot = Arc<Mutex<Option<Arc<Mutex<SoundState>>>>>;

pub struct AudioInner {
    pub slot: Slot,
    pub latency_ms: Arc<AtomicU32>,
    pub running: Arc<AtomicBool>,
    pub suspended: Arc<AtomicBool>,
    pub mixer: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for AudioInner {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(mixer) = self.mixer.lock().unwrap_or_else(|error| error.into_inner()).take() {
            let _ = mixer.join();
        }
    }
}
