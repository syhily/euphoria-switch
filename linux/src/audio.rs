use std::ffi::CString;
use std::ffi::c_char;
use std::ffi::c_int;
use std::ffi::c_long;
use std::ffi::c_uint;
use std::ffi::c_ulong;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use std::time::Duration;

use libloading::Library;
use yu_engine::engine::AudioOut;
use yu_sound::SoundState;

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const CHUNK_FRAMES: usize = 1024;
const LATENCY_US: u32 = 60_000;

const SND_PCM_STREAM_PLAYBACK: c_int = 0;
const SND_PCM_FORMAT_S16_LE: c_int = 2;
const SND_PCM_FORMAT_FLOAT_LE: c_int = 14;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;

type PcmHandle = *mut c_void;

type SndPcmOpen = unsafe extern "C" fn(*mut PcmHandle, *const c_char, c_int, c_int) -> c_int;
type SndPcmClose = unsafe extern "C" fn(PcmHandle) -> c_int;
type SndPcmSetParams = unsafe extern "C" fn(PcmHandle, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type SndPcmWritei = unsafe extern "C" fn(PcmHandle, *const c_void, c_ulong) -> c_long;
type SndPcmRecover = unsafe extern "C" fn(PcmHandle, c_int, c_int) -> c_int;
type SndPcmDrop = unsafe extern "C" fn(PcmHandle) -> c_int;
type SndPcmPrepare = unsafe extern "C" fn(PcmHandle) -> c_int;

struct AlsaApi {
    _library: Library,
    pcm_open: SndPcmOpen,
    pcm_close: SndPcmClose,
    pcm_set_params: SndPcmSetParams,
    pcm_writei: SndPcmWritei,
    pcm_recover: SndPcmRecover,
    pcm_drop: SndPcmDrop,
    pcm_prepare: SndPcmPrepare,
}

impl AlsaApi {
    fn load() -> Result<Self, String> {
        // SAFETY: libasound.so.2 is the standard ALSA userspace shared library on Linux; handle kept in _library.
        let library = unsafe { Library::new("libasound.so.2") }.map_err(|e| format!("load libasound.so.2: {e}"))?;
        unsafe {
            // SAFETY: symbols below match alsa-lib exported C ABI signatures and library outlives all uses.
            let pcm_open = *library
                .get::<SndPcmOpen>(b"snd_pcm_open\0")
                .map_err(|e| format!("snd_pcm_open: {e}"))?;
            // SAFETY: same ALSA library symbol binding invariant as above.
            let pcm_close = *library
                .get::<SndPcmClose>(b"snd_pcm_close\0")
                .map_err(|e| format!("snd_pcm_close: {e}"))?;
            // SAFETY: same ALSA library symbol binding invariant as above.
            let pcm_set_params = *library
                .get::<SndPcmSetParams>(b"snd_pcm_set_params\0")
                .map_err(|e| format!("snd_pcm_set_params: {e}"))?;
            // SAFETY: same ALSA library symbol binding invariant as above.
            let pcm_writei = *library
                .get::<SndPcmWritei>(b"snd_pcm_writei\0")
                .map_err(|e| format!("snd_pcm_writei: {e}"))?;
            // SAFETY: same ALSA library symbol binding invariant as above.
            let pcm_recover = *library
                .get::<SndPcmRecover>(b"snd_pcm_recover\0")
                .map_err(|e| format!("snd_pcm_recover: {e}"))?;
            // SAFETY: same ALSA library symbol binding invariant as above.
            let pcm_drop = *library
                .get::<SndPcmDrop>(b"snd_pcm_drop\0")
                .map_err(|e| format!("snd_pcm_drop: {e}"))?;
            // SAFETY: same ALSA library symbol binding invariant as above.
            let pcm_prepare = *library
                .get::<SndPcmPrepare>(b"snd_pcm_prepare\0")
                .map_err(|e| format!("snd_pcm_prepare: {e}"))?;
            Ok(Self {
                _library: library,
                pcm_open,
                pcm_close,
                pcm_set_params,
                pcm_writei,
                pcm_recover,
                pcm_drop,
                pcm_prepare,
            })
        }
    }
}

type SoundSlot = Arc<Mutex<Option<Arc<Mutex<SoundState>>>>>;

struct PcmWorker {
    api: AlsaApi,
    pcm: PcmHandle,
    use_float: bool,
    last_sound_id: usize,
}

impl PcmWorker {
    fn open() -> Result<Self, String> {
        let api = AlsaApi::load()?;
        let name = CString::new("default").map_err(|e| format!("pcm name: {e}"))?;
        for format in [SND_PCM_FORMAT_FLOAT_LE, SND_PCM_FORMAT_S16_LE] {
            let mut pcm: PcmHandle = std::ptr::null_mut();
            // SAFETY: pcm points to a writable handle slot; name is NUL-terminated; api holds libasound open.
            let rc = unsafe { (api.pcm_open)(&mut pcm, name.as_ptr(), SND_PCM_STREAM_PLAYBACK, 0) };
            if rc < 0 || pcm.is_null() {
                continue;
            }
            // SAFETY: pcm is an open playback handle owned by this worker thread.
            let cfg = unsafe {
                (api.pcm_set_params)(
                    pcm,
                    format,
                    SND_PCM_ACCESS_RW_INTERLEAVED,
                    CHANNELS as c_uint,
                    RATE,
                    1,
                    LATENCY_US,
                )
            };
            if cfg >= 0 {
                return Ok(Self {
                    api,
                    pcm,
                    use_float: format == SND_PCM_FORMAT_FLOAT_LE,
                    last_sound_id: 0,
                });
            }
            // SAFETY: pcm failed parameter setup and is closed once before retrying.
            unsafe { (api.pcm_close)(pcm) };
        }
        Err("ALSA default device rejected stereo 48kHz formats".to_string())
    }

    fn write_samples(&mut self, samples: &[f32]) {
        let frame_bytes = if self.use_float { 8usize } else { 4usize };
        let mut bytes = vec![0u8; samples.len() * frame_bytes];
        for (i, sample) in samples.iter().enumerate() {
            if self.use_float {
                let b = sample.to_le_bytes();
                bytes[i * 4..i * 4 + 4].copy_from_slice(&b);
            } else {
                let v = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                let b = v.to_le_bytes();
                bytes[i * 4..i * 4 + 2].copy_from_slice(&b);
            }
        }

        let mut frames_done = 0usize;
        let total_frames = CHUNK_FRAMES;
        while frames_done < total_frames {
            let byte_offset = frames_done * frame_bytes;
            let Some(ptr) = bytes.get(byte_offset..).map(|slice| slice.as_ptr()) else {
                break;
            };
            // SAFETY: ptr is valid for total_frames - frames_done interleaved frames; pcm is live on this thread.
            let written = unsafe {
                (self.api.pcm_writei)(self.pcm, ptr.cast::<c_void>(), (total_frames - frames_done) as c_ulong)
            };
            if written > 0 {
                frames_done = frames_done.saturating_add(written as usize);
            } else if written < 0 {
                // SAFETY: recover is called on the live pcm handle after an ALSA negative error code.
                let rc = unsafe { (self.api.pcm_recover)(self.pcm, written as c_int, 1) };
                if rc < 0 {
                    // SAFETY: re-prepares the pcm handle so subsequent writes can continue cleanly.
                    unsafe { (self.api.pcm_prepare)(self.pcm) };
                    break;
                }
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    fn run(mut self, state: SoundSlot, stop: Arc<AtomicBool>, suspended: Arc<AtomicBool>, latency: Arc<AtomicU32>) {
        let mut scratch = vec![0.0f32; CHUNK_FRAMES * CHANNELS];
        let mut was_suspended = false;
        latency.store(LATENCY_US / 1000, Ordering::Relaxed);

        while !stop.load(Ordering::Acquire) {
            if suspended.load(Ordering::Acquire) {
                if !was_suspended {
                    // SAFETY: pcm is live on this thread; drop discards queued samples for immediate pause.
                    unsafe { (self.api.pcm_drop)(self.pcm) };
                    was_suspended = true;
                }
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            if was_suspended {
                // SAFETY: pcm was suspended with snd_pcm_drop and is prepared to resume playback.
                unsafe { (self.api.pcm_prepare)(self.pcm) };
                was_suspended = false;
            }

            let current = {
                let guard = state.lock().unwrap_or_else(|p| p.into_inner());
                guard.clone()
            };
            let Some(sound) = current else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            let sound_id = Arc::as_ptr(&sound) as usize;
            if sound_id != self.last_sound_id {
                // SAFETY: flush any queued samples from the previous SoundState instance before mixing a new one.
                unsafe { (self.api.pcm_drop)(self.pcm) };
                // SAFETY: re-prepares pcm after snd_pcm_drop before the next writei.
                unsafe { (self.api.pcm_prepare)(self.pcm) };
                self.last_sound_id = sound_id;
            }

            let len = CHUNK_FRAMES * CHANNELS;
            yu_sound::SoundState::lock(&sound).render_and_advance(&mut scratch[..len], RATE, CHANNELS);
            self.write_samples(&scratch[..len]);
        }

        // SAFETY: pcm is closed exactly once on worker thread exit before dropping AlsaApi library handle.
        unsafe { (self.api.pcm_close)(self.pcm) };
    }
}

pub struct LinuxAudio {
    state: SoundSlot,
    stop: Arc<AtomicBool>,
    suspended: Arc<AtomicBool>,
    latency_ms: Arc<AtomicU32>,
    worker: Option<JoinHandle<()>>,
}

impl LinuxAudio {
    pub fn new() -> Result<Self, String> {
        let preflight = AlsaApi::load()?;
        drop(preflight);

        let state: SoundSlot = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let suspended = Arc::new(AtomicBool::new(false));
        let latency_ms = Arc::new(AtomicU32::new(0));

        let worker_state = Arc::clone(&state);
        let worker_stop = Arc::clone(&stop);
        let worker_suspended = Arc::clone(&suspended);
        let worker_latency = Arc::clone(&latency_ms);

        let worker = std::thread::Builder::new()
            .name("euphoria-alsa-audio".to_string())
            .spawn(move || match PcmWorker::open() {
                Ok(pcm) => pcm.run(worker_state, worker_stop, worker_suspended, worker_latency),
                Err(error) => log::warn!("ALSA playback init failed, running without audio: {error}"),
            })
            .map_err(|e| format!("failed to spawn ALSA audio thread: {e}"))?;

        Ok(Self {
            state,
            stop,
            suspended,
            latency_ms,
            worker: Some(worker),
        })
    }
}

impl AudioOut for LinuxAudio {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>) {
        {
            let mut sound = yu_sound::SoundState::lock(&state);
            sound.set_external_clock(true);
            sound.set_async_decode(true);
        }
        *self.state.lock().unwrap_or_else(|p| p.into_inner()) = Some(state);
    }

    fn detach(&mut self) {
        *self.state.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    fn latency_ms(&self) -> u32 {
        self.latency_ms.load(Ordering::Relaxed)
    }

    fn set_suspended(&mut self, suspended: bool) {
        self.suspended.store(suspended, Ordering::Release);
    }
}

impl Drop for LinuxAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
