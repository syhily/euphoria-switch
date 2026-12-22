use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Media::Audio::CALLBACK_EVENT;
use windows_sys::Win32::Media::Audio::HWAVEOUT;
use windows_sys::Win32::Media::Audio::WAVE_FORMAT_PCM;
use windows_sys::Win32::Media::Audio::WAVE_MAPPER;
use windows_sys::Win32::Media::Audio::WAVEFORMATEX;
use windows_sys::Win32::Media::Audio::WAVEHDR;
use windows_sys::Win32::Media::Audio::WHDR_DONE;
use windows_sys::Win32::Media::Audio::waveOutClose;
use windows_sys::Win32::Media::Audio::waveOutOpen;
use windows_sys::Win32::Media::Audio::waveOutPause;
use windows_sys::Win32::Media::Audio::waveOutPrepareHeader;
use windows_sys::Win32::Media::Audio::waveOutReset;
use windows_sys::Win32::Media::Audio::waveOutRestart;
use windows_sys::Win32::Media::Audio::waveOutUnprepareHeader;
use windows_sys::Win32::Media::Audio::waveOutWrite;
use windows_sys::Win32::Media::MMSYSERR_NOERROR;
use windows_sys::Win32::System::Threading::CreateEventW;
use windows_sys::Win32::System::Threading::SetEvent;
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use yu_engine::engine::AudioOut;
use yu_sound::SoundState;

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const NUM_BUFFERS: usize = 8;
const BUFFER_MS: u32 = 20;
const FRAMES_PER_BUFFER: usize = RATE as usize * BUFFER_MS as usize / 1000;
const BYTES_PER_BUFFER: usize = FRAMES_PER_BUFFER * CHANNELS * 2;
const TARGET_QUEUED_MS: u32 = 100;
const WAKE_TIMEOUT_MS: u32 = 40;

struct Slot {
    header: WAVEHDR,
    data: Vec<u8>,
    prepared: bool,
    in_queue: bool,
}

impl Slot {
    fn new() -> Self {
        let mut data = vec![0u8; BYTES_PER_BUFFER];
        let header = WAVEHDR {
            lpData: data.as_mut_ptr(),
            dwBufferLength: BYTES_PER_BUFFER as u32,
            dwBytesRecorded: 0,
            dwUser: 0,
            dwFlags: 0,
            dwLoops: 0,
            lpNext: std::ptr::null_mut(),
            reserved: 0,
        };
        Self {
            header,
            data,
            prepared: false,
            in_queue: false,
        }
    }

    fn prepare(&mut self, handle: HWAVEOUT) -> bool {
        if self.prepared {
            return true;
        }
        // SAFETY: self.data and self.header outlive all waveOut calls for this slot.
        unsafe {
            self.header.lpData = self.data.as_mut_ptr();
            self.header.dwBufferLength = BYTES_PER_BUFFER as u32;
            if waveOutPrepareHeader(handle, &raw mut self.header, std::mem::size_of::<WAVEHDR>() as u32)
                != MMSYSERR_NOERROR
            {
                return false;
            }
        }
        self.prepared = true;
        true
    }

    fn refresh_done(&mut self) {
        // SAFETY: header lives in self and is never reallocated.
        let flags = self.header.dwFlags;
        if self.in_queue && (flags & WHDR_DONE) != 0 {
            self.in_queue = false;
        }
    }

    fn submit_rendered(&mut self, handle: HWAVEOUT, samples: &[f32]) -> bool {
        if self.in_queue || !self.prepare(handle) {
            return false;
        }
        for (chunk, &sample) in self.data.chunks_exact_mut(2).zip(samples.iter()) {
            let v = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            let b = v.to_le_bytes();
            chunk[0] = b[0];
            chunk[1] = b[1];
        }
        // SAFETY: header is prepared and data buffer remains fixed at BYTES_PER_BUFFER.
        if unsafe { waveOutWrite(handle, &raw mut self.header, std::mem::size_of::<WAVEHDR>() as u32) }
            != MMSYSERR_NOERROR
        {
            return false;
        }
        self.in_queue = true;
        true
    }

    fn unprepare(&mut self, handle: HWAVEOUT) {
        if self.prepared && !self.in_queue {
            // SAFETY: header was prepared with this handle and is no longer queued.
            unsafe {
                let _ = waveOutUnprepareHeader(handle, &raw mut self.header, std::mem::size_of::<WAVEHDR>() as u32);
            }
            self.prepared = false;
        }
    }
}

// SAFETY: Slot owns its WAVEHDR buffer and is only moved between threads; waveOut access is serialized by event-driven
// ownership transfer.
unsafe impl Send for Slot {}

pub fn queued_latency_ms(active_buffers: usize) -> u32 {
    (active_buffers as u32).saturating_mul(BUFFER_MS)
}

struct Shared {
    sound: Option<Arc<Mutex<SoundState>>>,
}

pub struct WinAudio {
    handle: HWAVEOUT,
    event: windows_sys::Win32::Foundation::HANDLE,
    shared: Arc<Mutex<Shared>>,
    latency_ms: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

// SAFETY: WinAudio moves the HWAVEOUT handle and worker ownership to the engine thread; waveOut calls on a handle are
// not concurrent here.
unsafe impl Send for WinAudio {}

impl WinAudio {
    pub fn new() -> Result<Self, String> {
        let mut handle: HWAVEOUT = std::ptr::null_mut();
        let wfx = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * CHANNELS as u32 * 2,
            nBlockAlign: (CHANNELS * 2) as u16,
            wBitsPerSample: 16,
            cbSize: 0,
        };

        // SAFETY: CreateEventW receives valid null security attributes and null name, returning a new manual-reset
        // event handle checked for null.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if event.is_null() {
            return Err("CreateEventW for audio failed".to_string());
        }

        // SAFETY: handle and wfx point to valid stack storage with lifetime covering the waveOutOpen call and event is
        // a live HANDLE.
        let status = unsafe { waveOutOpen(&mut handle, WAVE_MAPPER, &wfx, event as usize, 0, CALLBACK_EVENT) };
        if status != MMSYSERR_NOERROR {
            // SAFETY: event was created successfully by CreateEventW above and is closed exactly once on this error
            // path.
            unsafe {
                CloseHandle(event);
            }
            return Err(format!("waveOutOpen failed with MMRESULT {status}"));
        }
        // SAFETY: handle was successfully opened by waveOutOpen above and is valid for waveOutPause.
        unsafe {
            let _ = waveOutPause(handle);
        }

        let shared = Arc::new(Mutex::new(Shared { sound: None }));
        let latency_ms = Arc::new(AtomicU32::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let shared_w = Arc::clone(&shared);
        let latency_w = Arc::clone(&latency_ms);
        let stop_w = Arc::clone(&stop);
        let handle_addr = handle as usize;
        let event_addr = event as usize;

        let worker = std::thread::Builder::new()
            .name("euphoria-waveout".to_string())
            .spawn(move || {
                let handle = handle_addr as HWAVEOUT;
                let event = event_addr as windows_sys::Win32::Foundation::HANDLE;
                let mut slots: Vec<Slot> = (0..NUM_BUFFERS).map(|_| Slot::new()).collect();
                for slot in slots.iter_mut() {
                    slot.prepare(handle);
                }
                let mut block_floats = vec![0f32; FRAMES_PER_BUFFER * CHANNELS];
                let mut paused = true;
                let mut last_sound_ptr: usize = 0;

                while !stop_w.load(Ordering::Acquire) {
                    // SAFETY: event is the live audio worker HANDLE captured by this thread and remains open until
                    // worker shutdown completes.
                    unsafe {
                        WaitForSingleObject(event, WAKE_TIMEOUT_MS);
                    }
                    for slot in slots.iter_mut() {
                        slot.refresh_done();
                    }
                    let current = shared_w.lock().unwrap_or_else(|e| e.into_inner()).sound.clone();
                    let cur_ptr = current.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize);

                    if cur_ptr != last_sound_ptr {
                        // SAFETY: handle is the open waveOut device owned by this worker thread and is not accessed
                        // concurrently.
                        unsafe {
                            let _ = waveOutPause(handle);
                            let _ = waveOutReset(handle);
                        }
                        for slot in slots.iter_mut() {
                            slot.refresh_done();
                            slot.in_queue = false;
                        }
                        paused = true;
                        last_sound_ptr = cur_ptr;
                        latency_w.store(0, Ordering::Relaxed);
                    }

                    let Some(sound) = current else {
                        continue;
                    };

                    let target_buffers = (TARGET_QUEUED_MS / BUFFER_MS) as usize;
                    let need = {
                        let active = slots.iter().filter(|s| s.in_queue).count();
                        target_buffers
                            .saturating_sub(active)
                            .min(slots.iter().filter(|s| !s.in_queue).count())
                    };
                    if need > 0 {
                        let mut st = yu_sound::SoundState::lock(&sound);
                        for slot in slots.iter_mut().filter(|s| !s.in_queue).take(need) {
                            st.render_and_advance(&mut block_floats, RATE, CHANNELS);
                            slot.submit_rendered(handle, &block_floats);
                        }
                    }

                    let active = slots.iter().filter(|s| s.in_queue).count();
                    if paused && active >= target_buffers.saturating_sub(1).max(1) {
                        // SAFETY: handle is the open waveOut device paused earlier in this loop and owned exclusively
                        // by the worker thread.
                        unsafe {
                            let _ = waveOutRestart(handle);
                        }
                        paused = false;
                    }
                    latency_w.store(queued_latency_ms(active), Ordering::Relaxed);
                }

                // SAFETY: handle is the open waveOut device owned by the worker thread during shutdown drain.
                unsafe {
                    let _ = waveOutReset(handle);
                }
                for _ in 0..50 {
                    for slot in slots.iter_mut() {
                        slot.refresh_done();
                    }
                    if slots.iter().all(|s| !s.in_queue) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                // SAFETY: handle is the open waveOut device still valid until waveOutClose after buffer unprepare.
                unsafe {
                    let _ = waveOutReset(handle);
                }
                for slot in slots.iter_mut() {
                    slot.in_queue = false;
                    slot.unprepare(handle);
                }
            })
            .map_err(|e| {
                // SAFETY: handle and event are valid live handles created by this thread and closed once when worker
                // spawn fails.
                unsafe {
                    let _ = waveOutClose(handle);
                    CloseHandle(event);
                }
                format!("spawn waveout thread failed: {e}")
            })?;

        Ok(Self {
            handle,
            event,
            shared,
            latency_ms,
            stop,
            worker: Some(worker),
        })
    }
}

impl AudioOut for WinAudio {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>) {
        {
            let mut s = yu_sound::SoundState::lock(&state);
            s.set_external_clock(true);
            s.set_async_decode(true);
        }
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).sound = Some(state);
        // SAFETY: self.event is a live event handle owned by WinAudio and SetEvent is safe to call with a valid HANDLE.
        unsafe {
            SetEvent(self.event);
        }
    }

    fn detach(&mut self) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).sound = None;
        // SAFETY: self.event is a live event handle owned by WinAudio and SetEvent is safe to call with a valid HANDLE.
        unsafe {
            SetEvent(self.event);
        }
    }

    fn latency_ms(&self) -> u32 {
        self.latency_ms.load(Ordering::Relaxed)
    }
}

impl Drop for WinAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // SAFETY: self.event and self.handle are live waveOut handles owned by self and accessed on the owning thread.
        unsafe {
            SetEvent(self.event);
            let _ = waveOutReset(self.handle);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        // SAFETY: Drop runs once on the owning thread with exclusive access to live self.handle and self.event handles.
        unsafe {
            let _ = waveOutClose(self.handle);
            CloseHandle(self.event);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::BUFFER_MS;
    use super::FRAMES_PER_BUFFER;
    use super::TARGET_QUEUED_MS;
    use super::queued_latency_ms;

    #[test]
    fn latency_tracks_queued_buffers() {
        assert_eq!(queued_latency_ms(0), 0);
        assert_eq!(queued_latency_ms(5), 100);
        assert!(queued_latency_ms(4) <= TARGET_QUEUED_MS);
        assert_eq!(FRAMES_PER_BUFFER * BUFFER_MS as usize, 960 * 20);
    }
}
