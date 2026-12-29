use std::alloc::Layout;
use std::alloc::alloc_zeroed;
use std::alloc::dealloc;
use std::ptr;

use crate::audio::pump::BYTES_PER_FRAME;
use crate::audio::pump::CHANNELS;
use crate::audio::pump::DEVICE_FRAMES;
use crate::audio::pump::RATE;

const SLOT_COUNT: usize = 4;
const SLOT_FRAMES: usize = DEVICE_FRAMES;
const SLOT_BYTES: usize = SLOT_FRAMES * BYTES_PER_FRAME;
const ALIGNMENT: usize = 0x1000;
const PCM_FORMAT_INT16: u32 = 2;
const CUR_PROCESS_HANDLE: u32 = 0xffff8001;

#[repr(C)]
struct AudioOutBuffer {
    next: *mut AudioOutBuffer,
    buffer: *mut core::ffi::c_void,
    buffer_size: u64,
    data_size: u64,
    data_offset: u64,
}

struct Slot {
    ptr: *mut u8,
    header: AudioOutBuffer,
    queued: bool,
}

// SAFETY: Slot pointers and headers are exclusively owned and accessed on the mixer thread.
unsafe impl Send for Slot {}

#[link(name = "nx")]
unsafe extern "C" {
    fn audoutInitialize() -> u32;
    fn audoutExit();
    fn audoutOpenAudioOut(
        device_name_in: *const u8,
        device_name_out: *mut u8,
        sample_rate_in: u32,
        channel_count_in: u32,
        sample_rate_out: *mut u32,
        channel_count_out: *mut u32,
        format: *mut u32,
        state: *mut u32,
    ) -> u32;
    fn audoutStartAudioOut() -> u32;
    fn audoutStopAudioOut() -> u32;
    fn audoutAppendAudioOutBuffer(buffer: *mut AudioOutBuffer) -> u32;
    fn audoutGetReleasedAudioOutBuffer(released: *mut *mut AudioOutBuffer, count: *mut u32) -> u32;
    fn audoutFlushAudioOutBuffers(flushed: *mut u8) -> u32;
    fn svcStoreProcessDataCache(process: u32, address: usize, size: usize) -> u32;
}

pub(crate) struct AudioQueue {
    slots: Vec<Slot>,
    started: bool,
}

impl AudioQueue {
    pub(crate) fn open() -> Result<Self, String> {
        // SAFETY: libnx audoutInitialize sets up process-wide audout service state and reference counts.
        let rc = unsafe { audoutInitialize() };
        if rc != 0 {
            return Err(format!("audoutInitialize failed: 0x{rc:08x}"));
        }

        let mut name_in = [0u8; 0x100];
        let mut name_out = [0u8; 0x100];
        let mut sample_rate = 0u32;
        let mut channel_count = 0u32;
        let mut format = 0u32;
        let mut state = 0u32;
        // SAFETY: name_in and name_out are 0x100-byte buffers matching libnx DEVICE_NAME_LENGTH.
        let rc = unsafe {
            audoutOpenAudioOut(
                name_in.as_mut_ptr(),
                name_out.as_mut_ptr(),
                RATE,
                CHANNELS as u32,
                &mut sample_rate,
                &mut channel_count,
                &mut format,
                &mut state,
            )
        };
        if rc != 0 {
            // SAFETY: balances the successful audoutInitialize above.
            unsafe { audoutExit() };
            return Err(format!("audoutOpenAudioOut failed: 0x{rc:08x}"));
        }
        if sample_rate != RATE || channel_count != CHANNELS as u32 || format != PCM_FORMAT_INT16 {
            // SAFETY: balances the successful audoutInitialize above.
            unsafe { audoutExit() };
            return Err(format!(
                "audout opened {sample_rate} Hz {channel_count}ch format {format}"
            ));
        }

        let layout = Layout::from_size_align(SLOT_BYTES, ALIGNMENT)
            .map_err(|error| format!("invalid audio buffer layout: {error}"))?;
        let mut slots = Vec::with_capacity(SLOT_COUNT);
        for _ in 0..SLOT_COUNT {
            // SAFETY: layout is non-zero size with power-of-two alignment.
            let ptr = unsafe { alloc_zeroed(layout) };
            if ptr.is_null() {
                for slot in slots.drain(..) {
                    deallocate_slot(slot, layout);
                }
                // SAFETY: balances the successful audoutInitialize above.
                unsafe { audoutExit() };
                return Err("failed to allocate aligned audio buffers".to_string());
            }
            let header = AudioOutBuffer {
                next: ptr::null_mut(),
                buffer: ptr.cast(),
                buffer_size: SLOT_BYTES as u64,
                data_size: 0,
                data_offset: 0,
            };
            slots.push(Slot {
                ptr,
                header,
                queued: false,
            });
        }

        // SAFETY: audout service was initialized and opened above.
        let rc = unsafe { audoutStartAudioOut() };
        if rc != 0 {
            for slot in slots.drain(..) {
                deallocate_slot(slot, layout);
            }
            // SAFETY: balances the successful audoutInitialize above.
            unsafe { audoutExit() };
            return Err(format!("audoutStartAudioOut failed: 0x{rc:08x}"));
        }

        Ok(Self { slots, started: true })
    }

    pub(crate) fn resume(&self) {
        if !self.started {
            // SAFETY: audout is open on this process; resuming starts playback of appended buffers.
            unsafe {
                audoutStartAudioOut();
            }
        }
    }

    pub(crate) fn pause(&mut self) {
        if self.started {
            // SAFETY: stops hardware playback while keeping previously queued buffers owned by audout.
            unsafe {
                audoutStopAudioOut();
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        if self.started {
            // SAFETY: stops playback before flushing so hardware stops reading pending buffers immediately.
            unsafe {
                audoutStopAudioOut();
            }
        }
        self.collect_released();
        // SAFETY: flushes queued audout buffers so they become reclaimable via audoutGetReleasedAudioOutBuffer.
        unsafe {
            audoutFlushAudioOutBuffers(ptr::null_mut());
        }
        for _ in 0..50 {
            self.collect_released();
            if self.slots.iter().all(|slot| !slot.queued) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if self.started {
            // SAFETY: restarts playback of any future buffers; buffers still owned by audout keep queued=true and are
            // not reused.
            unsafe {
                audoutStartAudioOut();
            }
        }
    }

    pub(crate) fn size(&mut self) -> u32 {
        self.collect_released();
        let bytes: usize = self
            .slots
            .iter()
            .filter(|slot| slot.queued)
            .map(|slot| slot.header.data_size as usize)
            .sum();
        u32::try_from(bytes).unwrap_or(u32::MAX)
    }

    pub(crate) fn queue_audio(&mut self, samples: &[i16]) -> Result<(), String> {
        self.collect_released();
        let mut offset = 0usize;
        while offset < samples.len() {
            let Some(index) = self.slots.iter().position(|slot| !slot.queued) else {
                break;
            };
            let capacity = SLOT_BYTES / size_of::<i16>();
            let count = (samples.len() - offset).min(capacity);
            let bytes = count * size_of::<i16>();
            // SAFETY: slot.ptr owns SLOT_BYTES and count * 2 <= SLOT_BYTES; sample slice is valid for count reads.
            unsafe {
                ptr::copy_nonoverlapping(samples.as_ptr().add(offset).cast::<u8>(), self.slots[index].ptr, bytes);
                svcStoreProcessDataCache(CUR_PROCESS_HANDLE, self.slots[index].ptr as usize, SLOT_BYTES);
            }
            {
                let slot = &mut self.slots[index];
                slot.header.data_size = bytes as u64;
                slot.header.data_offset = 0;
                slot.queued = true;
                // SAFETY: slot.header points at our owned aligned buffer and stays valid until released.
                let rc = unsafe { audoutAppendAudioOutBuffer(&mut slot.header) };
                if rc != 0 {
                    slot.queued = false;
                    return Err(format!("audoutAppendAudioOutBuffer failed: 0x{rc:08x}"));
                }
            }
            offset += count;
        }
        Ok(())
    }

    fn collect_released(&mut self) {
        let mut released: [*mut AudioOutBuffer; 16] = [ptr::null_mut(); 16];
        loop {
            released.fill(ptr::null_mut());
            let mut count = 0u32;
            // SAFETY: released holds pointers to up to 16 released headers owned by self.slots.
            let rc = unsafe { audoutGetReleasedAudioOutBuffer(released.as_mut_ptr(), &mut count) };
            if rc != 0 || count == 0 {
                break;
            }
            let n = (count as usize).min(released.len());
            for &p in released.iter().take(n) {
                let addr = p as usize;
                if let Some(slot) = self
                    .slots
                    .iter_mut()
                    .find(|slot| (&raw const slot.header) as usize == addr)
                {
                    slot.queued = false;
                }
            }
            if n < released.len() {
                break;
            }
        }
    }
}

impl Drop for AudioQueue {
    fn drop(&mut self) {
        if self.started {
            // SAFETY: stops device before flushing so hardware stops reading pending buffers.
            unsafe { audoutStopAudioOut() };
        }
        // SAFETY: flush asks audout to return all queued buffers to the released list.
        unsafe { audoutFlushAudioOutBuffers(ptr::null_mut()) };
        let mut waits = 0u32;
        let mut exited = false;
        while !self.slots.iter().all(|slot| !slot.queued) {
            self.collect_released();
            if self.slots.iter().all(|slot| !slot.queued) {
                break;
            }
            if waits >= 500 {
                // SAFETY: closing the audout session releases service ownership of any unreleased buffers.
                unsafe { audoutExit() };
                exited = true;
                break;
            }
            if waits % 32 == 31 {
                // SAFETY: repeated flush requests recovery of buffers still held by the service.
                unsafe { audoutFlushAudioOutBuffers(ptr::null_mut()) };
            }
            waits += 1;
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let layout = Layout::from_size_align(SLOT_BYTES, ALIGNMENT).unwrap_or(Layout::new::<u8>());
        for slot in self.slots.drain(..) {
            deallocate_slot(slot, layout);
        }
        if !exited {
            // SAFETY: releases the reference acquired by audoutInitialize in open().
            unsafe { audoutExit() };
        }
    }
}

fn deallocate_slot(slot: Slot, layout: Layout) {
    // SAFETY: slot.ptr was allocated with the same layout via alloc_zeroed in open().
    unsafe { dealloc(slot.ptr, layout) };
}
