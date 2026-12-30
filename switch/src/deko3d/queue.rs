use std::boxed::Box;
use std::sync::Arc;

use parking_lot::Mutex;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::Api;
use crate::deko3d::CommandBuffer;
use crate::deko3d::DeviceResult;
use crate::deko3d::ffi::DkFence;
use crate::deko3d::ffi::DkResult;
use crate::deko3d::ffi::dkFenceWait;
use crate::deko3d::ffi::dkQueueFlush;
use crate::deko3d::ffi::dkQueueIsInErrorState;
use crate::deko3d::ffi::dkQueuePresentImage;
use crate::deko3d::ffi::dkQueueSignalFence;
use crate::deko3d::ffi::dkQueueSubmitCommands;
use crate::deko3d::ffi::dkQueueWaitIdle;
use crate::deko3d::ring::FLUSH_ENTRIES;
use crate::deko3d::ring::RING_BUDGET;
use crate::deko3d::shared::Pending;
use crate::deko3d::shared::QueueState;
use crate::deko3d::shared::Shared;
use crate::deko3d::surface::Surface;
use crate::deko3d::texture::Texture;

const BUDGET_FENCE_WAIT_ROUNDS: u32 = 8;
const BUDGET_FENCE_WAIT_NS: i64 = 2_000_000;

fn drain_and_clear(queue: crate::deko3d::ffi::DkQueue, q: &mut QueueState) {
    // SAFETY: Queue belongs to the live device; waiting makes all submitted lists retire before handles drop.
    unsafe { dkQueueWaitIdle(queue) };
    q.idle();
}

// External constraint: wgpu-hal trait signatures include parameters that deko3d does not consume.
#[allow(unused_variables)]
impl hal::Queue for Queue {
    type A = Api;

    unsafe fn submit(
        &self,
        command_buffers: &[&CommandBuffer],
        surface_textures: &[&Texture],
        (fence, fence_value): (&Fence, hal::FenceValue),
    ) -> DeviceResult<()> {
        let queue = self.shared.queue;
        let mut q = self.shared.lock_queue();
        // SAFETY: The queue belongs to the live device and is locked for submission.
        if unsafe { dkQueueIsInErrorState(queue) } {
            return Err(hal::DeviceError::Lost);
        }
        q.reclaim();

        for cb in command_buffers {
            let entries = cb.recording.entries;
            let mut rounds = 0u32;
            while q.exceeds_budget(entries, FLUSH_ENTRIES, RING_BUDGET) {
                if rounds < BUDGET_FENCE_WAIT_ROUNDS {
                    rounds += 1;
                    q.reclaim_blocking(BUDGET_FENCE_WAIT_NS);
                    // SAFETY: queue is locked and owned by the device.
                    if unsafe { dkQueueIsInErrorState(queue) } {
                        drain_and_clear(queue, &mut q);
                        return Err(hal::DeviceError::Lost);
                    }
                } else {
                    // SAFETY: Queue drains before command list release.
                    unsafe { dkQueueWaitIdle(queue) };
                    q.idle();
                    break;
                }
            }
            if cb.recording.has_commands {
                q.add(entries);
                // SAFETY: Queue retains the Recording Arc until fence completion.
                unsafe { dkQueueSubmitCommands(queue, cb.recording.list) };
            }
        }
        q.add(FLUSH_ENTRIES);

        let mut through = Box::<DkFence>::default();
        // SAFETY: The ledger owns this fence through queue retirement.
        unsafe { dkQueueSignalFence(queue, &mut *through, false) };
        q.fenced(through);
        q.retain_recording(
            command_buffers
                .iter()
                .map(|cb| std::sync::Arc::clone(&cb.recording))
                .collect(),
        );
        let mut dk = Box::<DkFence>::default();
        // SAFETY: The HAL fence remains allocated until completion; flush submits its signal.
        unsafe {
            dkQueueSignalFence(queue, &mut *dk, true);
            dkQueueFlush(queue);
        }
        fence.state.lock().in_flight.push_back((fence_value, dk));
        Ok(())
    }
    unsafe fn wait_for_idle(&self) -> DeviceResult<()> {
        let mut q = self.shared.lock_queue();
        // SAFETY: The HAL holds exclusive queue access and retains the fence storage through the wait.
        unsafe { dkQueueWaitIdle(self.shared.queue) };
        q.idle();
        Ok(())
    }

    unsafe fn present(
        &self,
        surface: &Surface,
        texture: Texture,
        _damage_rects: &[wgt::Rect<u32>],
    ) -> Result<(), hal::SurfaceError> {
        let guard = surface.swapchain.lock();
        let c = guard.as_ref().ok_or(hal::SurfaceError::Outdated)?;
        let slot = texture.slot.ok_or(hal::SurfaceError::Other("not a surface texture"))?;
        {
            let mut q = c._shared.lock_queue();
            q.reclaim();
            // SAFETY: Queue and slot belong to the live locked swapchain; skip present when channel is broken.
            if unsafe { dkQueueIsInErrorState(c.queue) } {
                return Err(hal::SurfaceError::Lost);
            }
            let mut done = Box::<DkFence>::default();
            // SAFETY: dkQueuePresentImage flushes the queue itself, so the unflushed signal recorded ahead of it is
            // submitted together with the present; both calls target the live queue of the locked swapchain.
            unsafe {
                dkQueueSignalFence(c.queue, &mut *done, false);
                dkQueuePresentImage(c.queue, c.dk, slot);
            }
            q.add(FLUSH_ENTRIES);
            q.fenced(done);
        }
        let mut acquired_slot = surface.acquired_slot.lock();
        if acquired_slot.as_ref() == Some(&slot) {
            *acquired_slot = None;
        }
        Ok(())
    }

    unsafe fn get_timestamp_period(&self) -> f32 {
        625.0 / 384.0
    }
}

#[derive(Debug)]
pub struct Queue {
    pub(crate) shared: Arc<Shared>,
}

#[derive(Debug)]
pub struct Fence {
    pub(crate) state: Mutex<Pending>,
}

impl Fence {
    pub(crate) fn poll(&self) -> hal::FenceValue {
        let mut state = self.state.lock();
        while let Some((value, fence)) = state.in_flight.front_mut() {
            // SAFETY: The pending fence was signaled by this queue and is exclusively borrowed under its mutex.
            if unsafe { dkFenceWait(&mut **fence, 0) } != DkResult::DkResult_Success {
                break;
            }
            let value = *value;
            state.completed = state.completed.max(value);
            state.in_flight.pop_front();
        }
        state.completed
    }
}
