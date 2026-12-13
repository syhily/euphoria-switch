#![cfg_attr(test, allow(dead_code))]

use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use yu_engine::engine::AudioOut;
use yu_sound::SoundState;

use crate::audio_ring::SpscRing;

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const DEVICE_FRAMES: usize = 1024;
const TARGET_SAMPLES: usize = RATE as usize * CHANNELS * 300 / 1000;
const BURST_SAMPLES: usize = RATE as usize * CHANNELS * 60 / 1000;
const RING_SAMPLES: usize = RATE as usize * CHANNELS * 900 / 1000;

type Slot = Arc<Mutex<Option<Arc<Mutex<SoundState>>>>>;

unsafe extern "C" {
    fn yu_sdl_audio_open(
        out: *mut u32,
        userdata: *mut c_void,
        callback: extern "C" fn(*mut c_void, *mut i16, c_int),
    ) -> c_int;
    fn yu_sdl_audio_close(device: u32);
    fn yu_sdl_error() -> *const c_char;
}

#[derive(Clone)]
struct Shared {
    slot: Slot,
    ring: Arc<SpscRing>,
    running: Arc<AtomicBool>,
}

struct AudioInner {
    device: u32,
    slot: Slot,
    ring: Arc<SpscRing>,
    running: Arc<AtomicBool>,
    mixer: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Drop for AudioInner {
    fn drop(&mut self) {
        if self.device != 0 {
            unsafe { yu_sdl_audio_close(self.device) };
        }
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

#[derive(Clone)]
pub struct Audio {
    inner: Arc<AudioInner>,
}

impl Audio {
    pub fn new() -> Result<Self, String> {
        let slot = Slot::default();
        let ring = Arc::new(SpscRing::new(RING_SAMPLES));
        let running = Arc::new(AtomicBool::new(true));
        let mut inner = Arc::new(AudioInner {
            device: 0,
            slot: slot.clone(),
            ring: ring.clone(),
            running: running.clone(),
            mixer: Mutex::new(None),
        });
        let mut device = 0;
        let result = unsafe {
            yu_sdl_audio_open(
                &mut device,
                Arc::as_ptr(&inner) as *mut c_void,
                output_callback,
            )
        };
        if result != 0 {
            return Err(last_error());
        }
        Arc::get_mut(&mut inner).expect("audio owner").device = device;
        let mixer = spawn_mixer(Shared {
            slot,
            ring,
            running,
        })?;
        *inner
            .mixer
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(mixer);
        Ok(Self { inner })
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
        let frames = self.inner.ring.level() / CHANNELS;
        let device_frames = DEVICE_FRAMES * 2;
        ((frames + device_frames) * 1000 / RATE as usize) as u32
    }
}

extern "C" fn output_callback(userdata: *mut c_void, stream: *mut i16, bytes: c_int) {
    if userdata.is_null() || stream.is_null() || bytes <= 0 {
        return;
    }
    let inner = unsafe { &*(userdata as *const AudioInner) };
    let out = unsafe { std::slice::from_raw_parts_mut(stream, bytes as usize / 2) };
    let mut scratch = [0.0f32; DEVICE_FRAMES * CHANNELS];
    for chunk in out.chunks_mut(DEVICE_FRAMES * CHANNELS) {
        inner.ring.pop_into(&mut scratch[..chunk.len()]);
        for (output, sample) in chunk.iter_mut().zip(scratch.iter()) {
            *output = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        }
    }
}

fn spawn_mixer(shared: Shared) -> Result<std::thread::JoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("yu-audio-mix".to_string())
        .spawn(move || {
            let mut scratch = [0.0f32; BURST_SAMPLES];
            let mut last_state_id = 0usize;
            while shared.running.load(Ordering::Acquire) {
                let level = shared.ring.level();
                if level > TARGET_SAMPLES - BURST_SAMPLES {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let free = shared.ring.capacity().saturating_sub(level);
                let want = (TARGET_SAMPLES - level).min(free).min(BURST_SAMPLES);
                let frames = want / CHANNELS;
                if frames == 0 {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let state = shared
                    .slot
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
                    shared.ring.discard_all();
                }
                let samples = frames * CHANNELS;
                state
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .render_and_advance(&mut scratch[..samples], RATE, CHANNELS);
                shared.ring.push(&scratch[..samples]);
                std::thread::sleep(Duration::from_millis(1));
            }
        })
        .map_err(|error| format!("failed to start the audio mixing thread: {error}"))
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(yu_sdl_error()) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
#[export_name = "yu_sdl_audio_close"]
extern "C" fn audio_close_stub(_device: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_stops_and_joins_the_mixer_thread() {
        let running = Arc::new(AtomicBool::new(true));
        let thread_running = Arc::clone(&running);
        let (finished_tx, finished_rx) = std::sync::mpsc::channel();
        let mixer = std::thread::spawn(move || {
            while thread_running.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(1));
            }
            finished_tx.send(()).unwrap();
        });
        let inner = AudioInner {
            device: 0,
            slot: Slot::default(),
            ring: Arc::new(SpscRing::new(64)),
            running,
            mixer: Mutex::new(Some(mixer)),
        };

        drop(inner);

        assert!(
            finished_rx.try_recv().is_ok(),
            "Drop must wait for the mixer to exit"
        );
    }
}
