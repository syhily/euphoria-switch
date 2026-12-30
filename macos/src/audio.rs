use std::ffi::c_void;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use yu_engine::engine::AudioOut;
use yu_sound::SoundMixer;
use yu_sound::SoundState;

use crate::bindings::AURenderCallbackStruct;
use crate::bindings::AudioBufferList;
use crate::bindings::AudioComponentDescription;
use crate::bindings::AudioComponentFindNext;
use crate::bindings::AudioComponentInstanceDispose;
use crate::bindings::AudioComponentInstanceNew;
use crate::bindings::AudioOutputUnitStart;
use crate::bindings::AudioOutputUnitStop;
use crate::bindings::AudioStreamBasicDescription;
use crate::bindings::AudioTimeStamp;
use crate::bindings::AudioUnit;
use crate::bindings::AudioUnitGetProperty;
use crate::bindings::AudioUnitInitialize;
use crate::bindings::AudioUnitRenderActionFlags;
use crate::bindings::AudioUnitSetProperty;
use crate::bindings::AudioUnitUninitialize;
use crate::bindings::OSStatus;
use crate::bindings::UInt32;
use crate::bindings::kAudioFormatFlagIsFloat;
use crate::bindings::kAudioFormatFlagIsPacked;
use crate::bindings::kAudioFormatLinearPCM;
use crate::bindings::kAudioUnitManufacturer_Apple;
use crate::bindings::kAudioUnitProperty_SetRenderCallback;
use crate::bindings::kAudioUnitProperty_StreamFormat;
use crate::bindings::kAudioUnitScope_Input;
use crate::bindings::kAudioUnitSubType_DefaultOutput;
use crate::bindings::kAudioUnitType_Output;

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const TARGET_FRAMES: usize = RATE as usize * 150 / 1000;
const MAX_FRAMES: usize = RATE as usize * 500 / 1000;
const HIGH_WATER_FRAMES: usize = RATE as usize * 240 / 1000;
const PREROLL_FRAMES: usize = RATE as usize * 120 / 1000;
const CHUNK_FRAMES: usize = 1024;
struct StereoRing {
    data: Vec<f32>,
    head: usize,
    len: usize,
    capacity_frames: usize,
}

impl StereoRing {
    fn new(capacity_frames: usize) -> Self {
        Self {
            data: vec![0.0; capacity_frames * CHANNELS],
            head: 0,
            len: 0,
            capacity_frames,
        }
    }

    fn available(&self) -> usize {
        self.len
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    fn push(&mut self, samples: &[f32]) {
        let frames = samples.len() / CHANNELS;
        let count = frames.min(self.capacity_frames - self.len);
        for i in 0..count {
            let dst = ((self.head + self.len + i) % self.capacity_frames) * CHANNELS;
            self.data[dst..dst + CHANNELS].copy_from_slice(&samples[i * CHANNELS..i * CHANNELS + CHANNELS]);
        }
        self.len += count;
    }

    fn pop(&mut self, out: &mut [f32; CHANNELS]) -> bool {
        if self.len > 0 {
            let src = self.head * CHANNELS;
            out.copy_from_slice(&self.data[src..src + CHANNELS]);
            self.head = (self.head + 1) % self.capacity_frames;
            self.len -= 1;
            true
        } else {
            *out = [0.0, 0.0];
            false
        }
    }
}

struct CallbackState {
    ring: Mutex<StereoRing>,
    primed: std::sync::atomic::AtomicBool,
    underrun_frames: AtomicU64,
    last_render_frames: AtomicU32,
}

// SAFETY: AudioUnit callback locks only the mutex-guarded ring buffer and never performs blocking I/O.
unsafe extern "C" fn render_callback(
    in_ref_con: *mut c_void,
    io_action_flags: *mut AudioUnitRenderActionFlags,
    _in_time_stamp: *const AudioTimeStamp,
    _in_bus_number: UInt32,
    in_number_frames: UInt32,
    io_data: *mut AudioBufferList,
) -> OSStatus {
    if in_ref_con.is_null() || io_data.is_null() {
        return -50;
    }
    // SAFETY: AudioUnit passes back the live `CallbackState` pointer registered at render-callback setup.
    let state = unsafe { &*in_ref_con.cast::<CallbackState>() };
    state.last_render_frames.store(in_number_frames, Ordering::Relaxed);
    // SAFETY: CoreAudio provides a valid mutable `AudioBufferList` for `in_number_frames` during the render callback.
    let list = unsafe { &mut *io_data };
    let buffer_count = list.mNumberBuffers as usize;
    if buffer_count == 0 {
        return 0;
    }
    // SAFETY: AudioBufferList stores mBuffers contiguously starting at index 0 with mNumberBuffers entries.
    let buffers = unsafe { std::slice::from_raw_parts_mut(list.mBuffers.as_mut_ptr(), buffer_count) };
    let frames = in_number_frames as usize;

    // Layout for explicitly configured interleaved float32 48kHz stereo: 1 buffer, 2 channels, 4-byte float samples.
    let non_interleaved = buffers.len() > 1;
    let channels = if non_interleaved {
        buffers.len()
    } else {
        (buffers[0].mNumberChannels as usize).max(1)
    };

    if let Ok(mut ring) = state.ring.lock() {
        let mut underruns = 0u64;
        if !state.primed.load(Ordering::Acquire) {
            if ring.available() < PREROLL_FRAMES {
                underruns = frames as u64;
                for i in 0..frames {
                    if non_interleaved {
                        for buf in buffers.iter_mut().take(channels) {
                            // SAFETY: non-interleaved float buffer of `frames` elements.
                            unsafe {
                                *buf.mData.cast::<f32>().add(i) = 0.0;
                            }
                        }
                    } else if let Some(buf) = buffers.first_mut() {
                        // SAFETY: interleaved float buffer of `frames * channels` elements.
                        unsafe {
                            std::ptr::write_bytes(buf.mData.cast::<f32>().add(i * channels), 0u8, channels);
                        }
                    }
                }
                state.underrun_frames.fetch_add(underruns, Ordering::Relaxed);
                return 0;
            }
            state.primed.store(true, Ordering::Release);
        }
        for i in 0..frames {
            let mut frame = [0.0f32; CHANNELS];
            if !ring.pop(&mut frame) {
                underruns += 1;
                state.primed.store(false, Ordering::Release);
            }
            if non_interleaved {
                for (ch, buf) in buffers.iter_mut().take(channels).enumerate() {
                    let value = if ch == 0 { frame[0] } else { frame[1] };
                    // SAFETY: interleaved fallback for unexpected non-interleaved layouts (ASBD configured
                    // interleaved).
                    unsafe {
                        *buf.mData.cast::<f32>().add(i) = value;
                    }
                }
            } else if let Some(buf) = buffers.first_mut() {
                for ch in 0..channels {
                    let value = match ch {
                        0 => frame[0],
                        _ => frame[1],
                    };
                    // SAFETY: buffer has in_number_frames * mNumberChannels float samples per AudioUnit contract.
                    unsafe {
                        *buf.mData.cast::<f32>().add(i * channels + ch) = value;
                    }
                }
            }
        }
        state.underrun_frames.fetch_add(underruns, Ordering::Relaxed);
    } else {
        for buf in buffers.iter_mut() {
            // SAFETY: io_data buffers are valid for mDataByteSize bytes.
            unsafe { std::ptr::write_bytes(buf.mData.cast::<u8>(), 0, buf.mDataByteSize as usize) };
        }
    }
    let _ = io_action_flags;
    0
}

pub struct MacAudio {
    unit: AudioUnit,
    callback: Box<CallbackState>,
    state: Arc<Mutex<Option<Arc<Mutex<SoundState>>>>>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    latency_ms: Arc<AtomicU32>,
}

// SAFETY: AudioUnit callbacks lock only the mutex-guarded ring buffer; Drop stops the unit before freeing it.
unsafe impl Send for MacAudio {}

impl MacAudio {
    pub fn new() -> Result<Self, String> {
        let desc = AudioComponentDescription {
            componentType: kAudioUnitType_Output,
            componentSubType: kAudioUnitSubType_DefaultOutput,
            componentManufacturer: kAudioUnitManufacturer_Apple,
            componentFlags: 0,
            componentFlagsMask: 0,
        };
        // SAFETY: AudioUnit C ABI calls with valid struct pointers and owned AudioUnit handle.
        unsafe {
            let component = AudioComponentFindNext(std::ptr::null_mut(), &desc);
            if component.is_null() {
                return Err("AudioComponentFindNext(DefaultOutput) failed".to_string());
            }
            let mut unit: AudioUnit = std::ptr::null_mut();
            check_status(
                AudioComponentInstanceNew(component, &mut unit),
                "AudioComponentInstanceNew",
            )?;

            let mut asbd = AudioStreamBasicDescription {
                mSampleRate: f64::from(RATE),
                mFormatID: kAudioFormatLinearPCM,
                mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
                mBytesPerPacket: (CHANNELS * 4) as u32,
                mFramesPerPacket: 1,
                mBytesPerFrame: (CHANNELS * 4) as u32,
                mChannelsPerFrame: CHANNELS as u32,
                mBitsPerChannel: 32,
                mReserved: 0,
            };
            check_status(
                AudioUnitSetProperty(
                    unit,
                    kAudioUnitProperty_StreamFormat,
                    kAudioUnitScope_Input,
                    0,
                    std::ptr::from_mut(&mut asbd).cast::<c_void>(),
                    std::mem::size_of::<AudioStreamBasicDescription>() as u32,
                ),
                "AudioUnitSetProperty(StreamFormat 48k float32 interleaved)",
            )?;

            let mut verify: AudioStreamBasicDescription = std::mem::zeroed();
            let mut vsize = std::mem::size_of::<AudioStreamBasicDescription>() as u32;
            check_status(
                AudioUnitGetProperty(
                    unit,
                    kAudioUnitProperty_StreamFormat,
                    kAudioUnitScope_Input,
                    0,
                    std::ptr::from_mut(&mut verify).cast::<c_void>(),
                    &mut vsize,
                ),
                "AudioUnitGetProperty(StreamFormat)",
            )?;
            log::info!(
                "AudioUnit input stream format: rate={} flags=0x{:x} channels={}",
                verify.mSampleRate,
                verify.mFormatFlags,
                verify.mChannelsPerFrame
            );

            let mut callback = Box::new(CallbackState {
                ring: Mutex::new(StereoRing::new(MAX_FRAMES)),
                primed: std::sync::atomic::AtomicBool::new(false),
                underrun_frames: AtomicU64::new(0),
                last_render_frames: AtomicU32::new(0),
            });
            let state: Arc<Mutex<Option<Arc<Mutex<SoundState>>>>> = Arc::new(Mutex::new(None));
            let stop = Arc::new(AtomicBool::new(false));
            let latency_ms = Arc::new(AtomicU32::new(0));

            let cb = AURenderCallbackStruct {
                inputProc: Some(render_callback),
                inputProcRefCon: std::ptr::from_mut(&mut *callback).cast::<c_void>(),
            };
            check_status(
                AudioUnitSetProperty(
                    unit,
                    kAudioUnitProperty_SetRenderCallback,
                    kAudioUnitScope_Input,
                    0,
                    std::ptr::from_ref(&cb).cast::<c_void>(),
                    std::mem::size_of::<AURenderCallbackStruct>() as u32,
                ),
                "AudioUnitSetProperty(SetRenderCallback)",
            )?;

            check_status(AudioUnitInitialize(unit), "AudioUnitInitialize")?;
            check_status(AudioOutputUnitStart(unit), "AudioOutputUnitStart")?;

            let cb_state_ptr = std::ptr::from_ref(&*callback) as usize;
            let state_clone = state.clone();
            let stop_clone = stop.clone();
            let latency_clone = latency_ms.clone();

            let worker = std::thread::Builder::new()
                .name("euphoria-audio-mix".to_string())
                .spawn(move || {
                    let cb = &*(cb_state_ptr as *const CallbackState);
                    let mut last_sound_id = 0usize;
                    let mut scratch = vec![0.0f32; CHUNK_FRAMES * CHANNELS];
                    let mut mixer = SoundMixer::default();
                    while !stop_clone.load(Ordering::Acquire) {
                        let (queued, is_primed) = {
                            let r = cb.ring.lock().unwrap_or_else(|e| e.into_inner());
                            (r.available(), cb.primed.load(Ordering::Acquire))
                        };
                        latency_clone.store((queued * 1000 / RATE as usize) as u32, Ordering::Relaxed);
                        if queued >= HIGH_WATER_FRAMES {
                            std::thread::sleep(std::time::Duration::from_millis(4));
                            continue;
                        }
                        let current = state_clone.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        let Some(sound) = current else {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                            continue;
                        };
                        let id = Arc::as_ptr(&sound) as usize;
                        if last_sound_id != id {
                            cb.ring.lock().unwrap_or_else(|e| e.into_inner()).clear();
                            cb.primed.store(false, Ordering::Release);
                            last_sound_id = id;
                            continue;
                        }
                        let want = CHUNK_FRAMES.min(MAX_FRAMES.saturating_sub(queued));
                        if want == 0 {
                            std::thread::sleep(std::time::Duration::from_millis(2));
                            continue;
                        }
                        let len = want * CHANNELS;
                        mixer.render_and_advance(&sound, &mut scratch[..len], RATE, CHANNELS);
                        cb.ring.lock().unwrap_or_else(|e| e.into_inner()).push(&scratch[..len]);
                        if !is_primed && queued + want >= TARGET_FRAMES {
                            cb.primed.store(true, Ordering::Release);
                        }
                    }
                })
                .map_err(|error| format!("failed to spawn audio mixing thread: {error}"))?;

            Ok(Self {
                unit,
                callback,
                state,
                stop,
                worker: Some(worker),
                latency_ms,
            })
        }
    }

    pub fn underrun_frames(&self) -> u64 {
        self.callback.underrun_frames.load(Ordering::Relaxed)
    }
}

impl AudioOut for MacAudio {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>) {
        {
            let mut sound = yu_sound::SoundState::lock(&state);
            sound.set_external_clock(true);
            sound.set_async_decode(true);
        }
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    }

    fn detach(&mut self) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn latency_ms(&self) -> u32 {
        self.latency_ms.load(Ordering::Relaxed)
    }
}

impl Drop for MacAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        // SAFETY: AudioUnit C ABI pointers are valid live handles; Drop runs after AudioOutputUnitStop.
        unsafe {
            AudioOutputUnitStop(self.unit);
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
        }
    }
}

fn check_status(status: OSStatus, what: &str) -> Result<(), String> {
    if status == 0 {
        Ok(())
    } else {
        Err(format!("{what} failed with OSStatus {status}"))
    }
}
