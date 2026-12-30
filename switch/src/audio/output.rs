use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use std::time::Duration;

use yu_engine::engine::AudioOut;
use yu_sound::SoundMixer;
use yu_sound::SoundState;

use crate::audio::AudioInner;
use crate::audio::Slot;
use crate::audio::pump::CHANNELS;
use crate::audio::pump::MIX_QUANTUM_FRAMES;
use crate::audio::pump::PumpTracker;
use crate::audio::pump::RATE;
use crate::audio::pump::TARGET_FRAMES;
use crate::audio::pump::device_latency_ms;
use crate::audio::queue::AudioQueue;

struct Mixer {
    queue: AudioQueue,
    slot: Slot,
    running: Arc<AtomicBool>,
    suspended: Arc<AtomicBool>,
    latency_ms: Arc<AtomicU32>,
}

#[derive(Clone)]
pub struct Audio {
    inner: Arc<AudioInner>,
}

impl Audio {
    pub fn new() -> Result<Self, String> {
        let queue = AudioQueue::open()?;
        let slot = Slot::default();
        let running = Arc::new(AtomicBool::new(true));
        let suspended = Arc::new(AtomicBool::new(false));
        let latency_ms = Arc::new(AtomicU32::new(0));
        let mixer = spawn_mixer(Mixer {
            queue,
            slot: slot.clone(),
            running: running.clone(),
            suspended: suspended.clone(),
            latency_ms: latency_ms.clone(),
        })?;
        Ok(Self {
            inner: Arc::new(AudioInner {
                slot,
                latency_ms,
                running,
                suspended,
                mixer: Mutex::new(Some(mixer)),
            }),
        })
    }
}

impl AudioOut for Audio {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>) {
        {
            let mut guard = yu_sound::SoundState::lock(&state);
            guard.set_external_clock(true);
            guard.set_async_decode(true);
        }
        *self.inner.slot.lock().unwrap_or_else(|error| error.into_inner()) = Some(state);
    }

    fn detach(&mut self) {
        *self.inner.slot.lock().unwrap_or_else(|error| error.into_inner()) = None;
    }

    fn latency_ms(&self) -> u32 {
        self.inner.latency_ms.load(Ordering::Acquire)
    }

    fn set_suspended(&mut self, suspended: bool) {
        self.inner.suspended.store(suspended, Ordering::Release);
    }
}

fn spawn_mixer(mixer: Mixer) -> Result<JoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("yu-audio-mix".to_string())
        .stack_size(512 * 1024)
        .spawn(move || {
            let Mixer {
                mut queue,
                slot,
                running,
                suspended,
                latency_ms,
            } = mixer;
            let mut scratch = [0.0f32; TARGET_FRAMES * CHANNELS];
            let mut samples = [0i16; TARGET_FRAMES * CHANNELS];
            let mut tracker = PumpTracker::default();
            let mut mixer = SoundMixer::default();
            let mut paused = false;
            let mut idle_cleared = false;
            while running.load(Ordering::Acquire) {
                if suspended.load(Ordering::Acquire) {
                    if !paused {
                        queue.pause();
                        paused = true;
                        latency_ms.store(0, Ordering::Release);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                if paused {
                    queue.clear();
                    tracker.reset();
                    queue.resume();
                    paused = false;
                }
                let state = slot.lock().unwrap_or_else(|error| error.into_inner()).clone();
                let Some(state) = state else {
                    if !idle_cleared {
                        queue.clear();
                        latency_ms.store(0, Ordering::Release);
                        tracker.reset();
                        idle_cleared = true;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                idle_cleared = false;
                let action = {
                    let guard = yu_sound::SoundState::lock(&state);
                    tracker.plan(
                        Arc::as_ptr(&state) as usize,
                        guard.has_active_audio(),
                        queue.size() as usize,
                    )
                };
                if action.clear {
                    queue.clear();
                }
                if action.render_frames > 0 {
                    let count = action.render_frames * CHANNELS;
                    for chunk_start in (0..action.render_frames).step_by(MIX_QUANTUM_FRAMES) {
                        let frames = MIX_QUANTUM_FRAMES.min(action.render_frames - chunk_start);
                        let first = chunk_start * CHANNELS;
                        let last = first + frames * CHANNELS;
                        mixer.render_and_advance(&state, &mut scratch[first..last], RATE, CHANNELS);
                        std::thread::yield_now();
                    }
                    for (output, sample) in samples[..count].iter_mut().zip(&scratch[..count]) {
                        *output = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                    }
                    if let Err(error) = queue.queue_audio(&samples[..count]) {
                        log::warn!("queueing {count} audio samples failed: {error}");
                    }
                }
                latency_ms.store(device_latency_ms(queue.size() as usize), Ordering::Release);
                std::thread::sleep(Duration::from_millis(2));
            }
            queue.pause();
        })
        .map_err(|error| format!("failed to start the audio mixing thread: {error}"))
}
