use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::Media::MMSYSERR_NOERROR;

use yu_engine::engine::AudioOut;
use yu_sound::SoundState;

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const NUM_BUFFERS: usize = 12;
const BUFFER_MS: usize = 20;
const FRAMES_PER_BUFFER: usize = RATE as usize * BUFFER_MS / 1000;
const BYTES_PER_BUFFER: usize = FRAMES_PER_BUFFER * CHANNELS * 2;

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
}

unsafe impl Send for Slot {}

struct Shared {
    sound: Option<Arc<Mutex<SoundState>>>,
}

pub struct WinAudio {
    handle: HWAVEOUT,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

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
        unsafe {
            let status = waveOutOpen(&mut handle, WAVE_MAPPER, &wfx, 0, 0, CALLBACK_NULL);
            if status != MMSYSERR_NOERROR {
                return Err(format!("waveOutOpen failed with MMRESULT {status}"));
            }
        }

        let shared = Arc::new(Mutex::new(Shared { sound: None }));
        let stop = Arc::new(AtomicBool::new(false));
        let mut slots: Vec<Slot> = (0..NUM_BUFFERS).map(|_| Slot::new()).collect();

        let handle_addr = handle as usize;
        let shared_w = Arc::clone(&shared);
        let stop_w = Arc::clone(&stop);
        let slots_box = Box::new(std::mem::take(&mut slots));

        let worker = std::thread::Builder::new()
            .name("euphoria-waveout".to_string())
            .spawn(move || {
                let mut slots = *slots_box;
                let handle = handle_addr as HWAVEOUT;
                let mut floats = vec![0f32; FRAMES_PER_BUFFER * CHANNELS];
                let mut sound_ptr_id = 0usize;
                while !stop_w.load(Ordering::Acquire) {
                    for slot in &mut slots {
                        if slot.in_queue {
                            let flags = unsafe { (*(&raw const slot.header)).dwFlags };
                            if (flags & WHDR_DONE) != 0 {
                                if slot.prepared {
                                    unsafe {
                                        let _ = waveOutUnprepareHeader(
                                            handle,
                                            &raw mut slot.header,
                                            std::mem::size_of::<WAVEHDR>() as u32,
                                        );
                                    }
                                    slot.prepared = false;
                                }
                                slot.in_queue = false;
                            }
                        }
                    }

                    let sound = shared_w.lock().unwrap_or_else(|e| e.into_inner()).sound.clone();
                    let Some(sound) = sound else {
                        std::thread::sleep(std::time::Duration::from_millis(15));
                        continue;
                    };
                    let id = Arc::as_ptr(&sound) as usize;
                    if id != sound_ptr_id {
                        sound_ptr_id = id;
                    }

                    let idle: Vec<usize> = slots
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| !s.in_queue)
                        .map(|(i, _)| i)
                        .collect();
                    if idle.is_empty() {
                        std::thread::sleep(std::time::Duration::from_millis(3));
                        continue;
                    }

                    for idx in idle {
                        if stop_w.load(Ordering::Acquire) {
                            break;
                        }
                        {
                            let mut s = yu_sound::SoundState::lock(&sound);
                            s.render_and_advance(&mut floats, RATE, CHANNELS);
                        }
                        let slot = &mut slots[idx];
                        for (i, sample) in floats.iter().enumerate() {
                            let v = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
                            let b = v.to_le_bytes();
                            slot.data[i * 2] = b[0];
                            slot.data[i * 2 + 1] = b[1];
                        }
                        unsafe {
                            slot.header.lpData = slot.data.as_mut_ptr();
                            slot.header.dwBufferLength = BYTES_PER_BUFFER as u32;
                            slot.header.dwFlags = 0;
                            let hdr_ptr = &raw mut slot.header;
                            if waveOutPrepareHeader(handle, hdr_ptr, std::mem::size_of::<WAVEHDR>() as u32)
                                != MMSYSERR_NOERROR
                            {
                                continue;
                            }
                            slot.prepared = true;
                            if waveOutWrite(handle, hdr_ptr, std::mem::size_of::<WAVEHDR>() as u32)
                                != MMSYSERR_NOERROR
                            {
                                let _ = waveOutUnprepareHeader(handle, hdr_ptr, std::mem::size_of::<WAVEHDR>() as u32);
                                slot.prepared = false;
                                continue;
                            }
                            slot.in_queue = true;
                        }
                    }
                }

                unsafe {
                    let _ = waveOutReset(handle);
                }
                for slot in &mut slots {
                    if slot.prepared {
                        unsafe {
                            let _ = waveOutUnprepareHeader(
                                handle,
                                &raw mut slot.header,
                                std::mem::size_of::<WAVEHDR>() as u32,
                            );
                        }
                        slot.prepared = false;
                    }
                    slot.in_queue = false;
                }
            })
            .map_err(|e| format!("spawn waveOut thread failed: {e}"))?;

        Ok(Self {
            handle,
            shared,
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
    }

    fn detach(&mut self) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).sound = None;
    }

    fn latency_ms(&self) -> u32 {
        40
    }
}

impl Drop for WinAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        unsafe {
            let _ = waveOutReset(self.handle);
            let _ = waveOutClose(self.handle);
        }
    }
}
