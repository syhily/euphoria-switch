use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use std::time::Duration;

use sdl2::AudioSubsystem;
use sdl2::audio::AudioFormat;
use sdl2::audio::AudioQueue;
use sdl2::audio::AudioSpecDesired;
use yu_engine::engine::AudioOut;
use yu_sound::SoundState;

use crate::audio::AudioInner;
use crate::audio::Slot;
use crate::audio::pump::CHANNELS;
use crate::audio::pump::DEVICE_FRAMES;
use crate::audio::pump::PumpTracker;
use crate::audio::pump::RATE;
use crate::audio::pump::TARGET_FRAMES;
use crate::audio::pump::device_latency_ms;

struct Queue(AudioQueue<i16>);

// SAFETY: rust-sdl2 marks handles !Send so SDL_Quit stays on the init thread; AudioQueue is a device id whose
// queued-audio entry points (SDL_QueueAudio, SDL_ClearQueuedAudio, SDL_CloseAudioDevice) lock the device internally.
unsafe impl Send for Queue {}

struct Mixer {
    queue: Queue,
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
    pub fn new(audio: &AudioSubsystem) -> Result<Self, String> {
        let spec = AudioSpecDesired {
            freq: Some(RATE as i32),
            channels: Some(CHANNELS as u8),
            samples: Some(DEVICE_FRAMES as u16),
        };
        let queue = audio.open_queue::<i16, _>(None, &spec)?;
        let obtained = queue.spec();
        if obtained.freq != RATE as i32
            || obtained.format != AudioFormat::s16_sys()
            || obtained.channels as usize != CHANNELS
        {
            return Err(format!(
                "the audio device opened as {} Hz {:?} with {} channels",
                obtained.freq, obtained.format, obtained.channels
            ));
        }
        queue.resume();
        let slot = Slot::default();
        let running = Arc::new(AtomicBool::new(true));
        let suspended = Arc::new(AtomicBool::new(false));
        let latency_ms = Arc::new(AtomicU32::new(0));
        let mixer = spawn_mixer(Mixer {
            queue: Queue(queue),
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
        .spawn(move || {
            let Mixer {
                queue,
                slot,
                running,
                suspended,
                latency_ms,
            } = mixer;
            let mut scratch = [0.0f32; TARGET_FRAMES * CHANNELS];
            let mut samples = [0i16; TARGET_FRAMES * CHANNELS];
            let mut tracker = PumpTracker::default();
            let mut paused = false;
            while running.load(Ordering::Acquire) {
                if suspended.load(Ordering::Acquire) {
                    if !paused {
                        queue.0.pause();
                        paused = true;
                        latency_ms.store(0, Ordering::Release);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                if paused {
                    queue.0.clear();
                    tracker.reset();
                    queue.0.resume();
                    paused = false;
                }
                let state = slot.lock().unwrap_or_else(|error| error.into_inner()).clone();
                let Some(state) = state else {
                    queue.0.clear();
                    latency_ms.store(0, Ordering::Release);
                    tracker.reset();
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let mut guard = yu_sound::SoundState::lock(&state);
                let action = tracker.plan(
                    Arc::as_ptr(&state) as usize,
                    guard.has_active_audio(),
                    queue.0.size() as usize,
                );
                if action.clear {
                    queue.0.clear();
                }
                if action.render_frames > 0 {
                    let count = action.render_frames * CHANNELS;
                    guard.render_and_advance(&mut scratch[..count], RATE, CHANNELS);
                    for (output, sample) in samples[..count].iter_mut().zip(&scratch[..count]) {
                        *output = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                    }
                    if let Err(error) = queue.0.queue_audio(&samples[..count]) {
                        log::warn!("queueing {count} audio samples failed: {error}");
                    }
                }
                latency_ms.store(device_latency_ms(queue.0.size() as usize), Ordering::Release);
                std::thread::sleep(Duration::from_millis(2));
            }
        })
        .map_err(|error| format!("failed to start the audio mixing thread: {error}"))
}
