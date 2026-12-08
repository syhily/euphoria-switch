use std::ffi::{c_int, CStr};
use std::sync::{Arc, Mutex};

use yu_engine::engine::AudioOut;
use yu_sound::SoundState;

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const FRAMES: usize = 1024;

unsafe extern "C" {
    fn yu_sdl_audio_open(out: *mut u32) -> c_int;
    fn yu_sdl_audio_close(device: u32);
    fn yu_sdl_audio_queue(device: u32, samples: *const f32, bytes: usize) -> c_int;
    fn yu_sdl_audio_clear(device: u32);
    fn yu_sdl_audio_queued(device: u32) -> u32;
    fn yu_sdl_error() -> *const std::ffi::c_char;
}

struct AudioInner {
    device: u32,
    state: Option<Arc<Mutex<SoundState>>>,
    scratch: Vec<f32>,
}

impl Drop for AudioInner {
    fn drop(&mut self) {
        unsafe { yu_sdl_audio_close(self.device) };
    }
}

#[derive(Clone)]
pub struct Audio {
    inner: Arc<Mutex<AudioInner>>,
}

impl Audio {
    pub fn new() -> Result<Self, String> {
        let mut device = 0;
        if unsafe { yu_sdl_audio_open(&mut device) } != 0 {
            return Err(last_error());
        }
        Ok(Self {
            inner: Arc::new(Mutex::new(AudioInner {
                device,
                state: None,
                scratch: vec![0.0; FRAMES * CHANNELS],
            })),
        })
    }

    pub fn pump(&self) -> Result<(), String> {
        if self.latency_ms() >= 120 {
            return Ok(());
        }
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        let Some(state) = inner.state.clone() else {
            return Ok(());
        };
        let mut sound = state.lock().unwrap_or_else(|error| error.into_inner());
        sound.render_and_advance(&mut inner.scratch, RATE, CHANNELS);
        if unsafe {
            yu_sdl_audio_queue(
                inner.device,
                inner.scratch.as_ptr(),
                inner.scratch.len() * size_of::<f32>(),
            )
        } == 0
        {
            Ok(())
        } else {
            Err(last_error())
        }
    }
}

impl AudioOut for Audio {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>) {
        state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .set_external_clock(true);
        self.inner
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .state = Some(state);
    }

    fn detach(&mut self) {
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        inner.state = None;
        unsafe { yu_sdl_audio_clear(inner.device) };
    }

    fn latency_ms(&self) -> u32 {
        let device = self
            .inner
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .device;
        let bytes = unsafe { yu_sdl_audio_queued(device) };
        (bytes as u64 * 1000 / (RATE as u64 * CHANNELS as u64 * size_of::<f32>() as u64)) as u32
    }
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(yu_sdl_error()) }
        .to_string_lossy()
        .into_owned()
}
