use std::boxed::Box;
use std::sync::Arc;

use parking_lot::Mutex;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::Api;
use crate::deko3d::DeviceResult;
use crate::deko3d::command::CommandBuffer;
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
use crate::deko3d::shared::Shared;
use crate::deko3d::stats;
use crate::deko3d::surface::Surface;
use crate::deko3d::texture::Texture;

const BUDGET_FENCE_WAIT_ROUNDS: u32 = 8;
const BUDGET_FENCE_WAIT_NS: i64 = 2_000_000;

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
        if unsafe { dkQueueIsInErrorState(queue) } {
            return Err(hal::DeviceError::Lost);
        }
        let mut q = self.shared.lock_queue();
        let started = stats::ticks();
        q.reclaim();

        for cb in command_buffers {
            for &(list, entries) in &cb.lists {
                let mut rounds = 0u32;
                while q.exceeds_budget(entries, FLUSH_ENTRIES, RING_BUDGET) {
                    if rounds < BUDGET_FENCE_WAIT_ROUNDS {
                        rounds += 1;
                        q.reclaim_blocking(BUDGET_FENCE_WAIT_NS);
                        if unsafe { dkQueueIsInErrorState(queue) } {
                            q.idle();
                            return Err(hal::DeviceError::Lost);
                        }
                    } else {
                        unsafe { dkQueueWaitIdle(queue) };
                        q.idle();
                        break;
                    }
                }
                stats::RING_WAITS.fetch_add(rounds.into(), core::sync::atomic::Ordering::Relaxed);
                q.add(entries);
                unsafe { dkQueueSubmitCommands(queue, list) };
            }
        }
        q.add(FLUSH_ENTRIES);

        let mut through = Box::new(unsafe { core::mem::zeroed::<DkFence>() });
        unsafe { dkQueueSignalFence(queue, &mut *through, false) };
        q.fenced(through);
        let mut dk = Box::new(unsafe { core::mem::zeroed::<DkFence>() });
        unsafe {
            dkQueueSignalFence(queue, &mut *dk, true);
            dkQueueFlush(queue);
        }
        fence.state.lock().in_flight.push((fence_value, dk));
        stats::SUBMITS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        stats::SUBMIT_TICKS.fetch_add(stats::ticks() - started, core::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
    unsafe fn wait_for_idle(&self) -> DeviceResult<()> {
        let mut q = self.shared.lock_queue();
        q.idle();
        unsafe { dkQueueWaitIdle(self.shared.queue) };
        Ok(())
    }

    unsafe fn present(
        &self,
        surface: &Surface,
        texture: Texture,
        _damage_rects: &[wgt::Rect<u32>],
    ) -> Result<(), hal::SurfaceError> {
        let mut guard = surface.swapchain.lock();
        let c = guard.as_mut().ok_or(hal::SurfaceError::Outdated)?;
        let slot = texture.slot.ok_or(hal::SurfaceError::Other("not a surface texture"))?;
        let previous = {
            let mut q = c._shared.lock_queue();
            q.add(FLUSH_ENTRIES);
            unsafe { dkQueuePresentImage(c.queue, c.dk, slot) };
            q.add(FLUSH_ENTRIES);
            let mut done = Box::new(unsafe { core::mem::zeroed::<DkFence>() });
            unsafe { dkQueueSignalFence(c.queue, &mut *done, true) };
            c.last_frame.replace(done)
        };
        if let Some(mut before) = previous {
            let started = stats::ticks();
            unsafe { dkFenceWait(&mut *before, -1) };
            stats::FRAME_WAIT_TICKS.fetch_add(stats::ticks() - started, core::sync::atomic::Ordering::Relaxed);
        }
        let mut acquired_slot = surface.acquired_slot.lock();
        if acquired_slot.as_ref() == Some(&slot) {
            *acquired_slot = None;
        }
        stats::present();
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

unsafe impl Send for Fence {}
unsafe impl Sync for Fence {}

impl Fence {
    pub(crate) fn poll(&self) -> hal::FenceValue {
        let mut state = self.state.lock();
        while let Some((value, fence)) = state.in_flight.first_mut() {
            if unsafe { dkFenceWait(&mut **fence, 0) } != DkResult::DkResult_Success {
                break;
            }
            let value = *value;
            state.completed = state.completed.max(value);
            state.in_flight.remove(0);
        }
        state.completed
    }
}
