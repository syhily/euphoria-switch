use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sdl2::audio::{AudioFormat, AudioQueue, AudioSpecDesired};
use sdl2::AudioSubsystem;
use yu_engine::engine::AudioOut;
use yu_sound::SoundState;

use super::{AudioInner, Slot};

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const DEVICE_FRAMES: usize = 1024;
const TARGET_SAMPLES: usize = RATE as usize * CHANNELS * 300 / 1000;
const BURST_SAMPLES: usize = RATE as usize * CHANNELS * 60 / 1000;
const MAX_SAMPLES: usize = RATE as usize * CHANNELS * 900 / 1000;

struct Queue(AudioQueue<i16>);

// rust-sdl2 makes every handle `!Send` so that `SDL_Quit` stays on the thread that called
// `sdl2::init()`. An `AudioQueue` is only a device id plus a subsystem reference, and SDL's
// queued-audio entry points (`SDL_QueueAudio`, `SDL_ClearQueuedAudio`, `SDL_CloseAudioDevice`)
// take the device lock themselves and may be called from any thread.
unsafe impl Send for Queue {}

struct Mixer {
    queue: Queue,
    slot: Slot,
    running: Arc<AtomicBool>,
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
        let latency_ms = Arc::new(AtomicU32::new(0));
        let mixer = spawn_mixer(Mixer {
            queue: Queue(queue),
            slot: slot.clone(),
            running: running.clone(),
            latency_ms: latency_ms.clone(),
        })?;
        Ok(Self {
            inner: Arc::new(AudioInner {
                slot,
                latency_ms,
                running,
                mixer: Mutex::new(Some(mixer)),
            }),
        })
    }
}

impl AudioOut for Audio {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>) {
        {
            let mut guard = state.lock().unwrap_or_else(|error| error.into_inner());
            guard.set_external_clock(true);
            guard.set_async_decode(true);
        }
        *self
            .inner
            .slot
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(state);
    }

    fn detach(&mut self) {
        *self
            .inner
            .slot
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
    }

    fn latency_ms(&self) -> u32 {
        self.inner.latency_ms.load(Ordering::Acquire)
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
                latency_ms,
            } = mixer;
            let mut scratch = [0.0f32; BURST_SAMPLES];
            let mut samples = [0i16; BURST_SAMPLES];
            let mut last_state_id = 0usize;
            while running.load(Ordering::Acquire) {
                let level = queue.0.size() as usize / (CHANNELS * size_of::<i16>());
                let queued_frames = level / CHANNELS + DEVICE_FRAMES * 2;
                latency_ms.store(
                    (queued_frames * 1000 / RATE as usize) as u32,
                    Ordering::Release,
                );
                if level > TARGET_SAMPLES - BURST_SAMPLES {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let free = MAX_SAMPLES.saturating_sub(level);
                let want = (TARGET_SAMPLES - level).min(free).min(BURST_SAMPLES);
                let frames = want / CHANNELS;
                if frames == 0 {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let state = slot
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone();
                let Some(state) = state else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let state_id = Arc::as_ptr(&state) as usize;
                if state_id != last_state_id {
                    last_state_id = state_id;
                    queue.0.clear();
                }
                let len = frames * CHANNELS;
                state
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .render_and_advance(&mut scratch[..len], RATE, CHANNELS);
                for (output, sample) in samples[..len].iter_mut().zip(&scratch[..len]) {
                    *output = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                }
                if let Err(error) = queue.0.queue_audio(&samples[..len]) {
                    log::warn!("queueing {len} audio samples failed: {error}");
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        })
        .map_err(|error| format!("failed to start the audio mixing thread: {error}"))
}
