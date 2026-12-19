use super::*;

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
        let started = stats::ticks();
        q.reclaim();

        for cb in command_buffers {
            for &(list, entries) in &cb.lists {
                if q.in_flight + entries + FLUSH_ENTRIES > RING_BUDGET {
                    unsafe { dkQueueWaitIdle(queue) };
                    q.idle();
                    stats::RING_WAITS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                }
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
        let mut q = c._shared.lock_queue();
        q.add(FLUSH_ENTRIES);
        unsafe { dkQueuePresentImage(c.queue, c.dk, slot) };
        q.add(FLUSH_ENTRIES);
        let mut done = Box::new(unsafe { core::mem::zeroed::<DkFence>() });
        unsafe { dkQueueSignalFence(c.queue, &mut *done, true) };
        let before = c.last_frame.replace(done);
        drop(q);
        if let Some(mut before) = before {
            let started = stats::ticks();
            unsafe { dkFenceWait(&mut *before, -1) };
            stats::FRAME_WAIT_TICKS.fetch_add(stats::ticks() - started, core::sync::atomic::Ordering::Relaxed);
        }
        stats::present();
        Ok(())
    }

    unsafe fn get_timestamp_period(&self) -> f32 {
        625.0 / 384.0
    }
}
