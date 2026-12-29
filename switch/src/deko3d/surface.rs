use core::ffi::c_void;
use core::ptr;
use core::time::Duration;
use std::boxed::Box;
use std::sync::Arc;
use std::vec::Vec;

use parking_lot::Mutex;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::Api;
use crate::deko3d::DkCmdBuf;
use crate::deko3d::align_up;
use crate::deko3d::conv;
use crate::deko3d::device::Device;
use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkCmdBufMaker;
use crate::deko3d::ffi::DkColorMask_RGBA;
use crate::deko3d::ffi::DkColorWriteState;
use crate::deko3d::ffi::DkImage;
use crate::deko3d::ffi::DkImageFlags_HwCompression;
use crate::deko3d::ffi::DkImageFlags_UsagePresent;
use crate::deko3d::ffi::DkImageFlags_UsageRender;
use crate::deko3d::ffi::DkImageLayout;
use crate::deko3d::ffi::DkImageLayoutMaker;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_Image;
use crate::deko3d::ffi::DkQueue;
use crate::deko3d::ffi::DkScissor;
use crate::deko3d::ffi::DkSwapchain;
use crate::deko3d::ffi::DkSwapchainMaker;
use crate::deko3d::ffi::dkCmdBufAddMemory;
use crate::deko3d::ffi::dkCmdBufBindColorWriteState;
use crate::deko3d::ffi::dkCmdBufBindRenderTargets;
use crate::deko3d::ffi::dkCmdBufClearColor;
use crate::deko3d::ffi::dkCmdBufCreate;
use crate::deko3d::ffi::dkCmdBufDestroy;
use crate::deko3d::ffi::dkCmdBufFinishList;
use crate::deko3d::ffi::dkCmdBufSetScissors;
use crate::deko3d::ffi::dkImageInitialize;
use crate::deko3d::ffi::dkImageLayoutGetAlignment;
use crate::deko3d::ffi::dkImageLayoutGetSize;
use crate::deko3d::ffi::dkImageLayoutInitialize;
use crate::deko3d::ffi::dkMemBlockDestroy;
use crate::deko3d::ffi::dkQueueAcquireImage;
use crate::deko3d::ffi::dkQueueFlush;
use crate::deko3d::ffi::dkQueueIsInErrorState;
use crate::deko3d::ffi::dkQueuePresentImage;
use crate::deko3d::ffi::dkQueueSubmitCommands;
use crate::deko3d::ffi::dkQueueWaitIdle;
use crate::deko3d::ffi::dkSwapchainCreate;
use crate::deko3d::ffi::dkSwapchainDestroy;
use crate::deko3d::ffi::dkSwapchainSetSwapInterval;
use crate::deko3d::mem_block;
use crate::deko3d::queue::Fence;
use crate::deko3d::ring::FLUSH_ENTRIES;
use crate::deko3d::shared::Shared;
use crate::deko3d::texture::Texture;

impl Surface {
    unsafe fn release(&self) {
        if let Some(c) = self.swapchain.lock().take() {
            let mut q = c._shared.lock_queue();
            // SAFETY: The swapchain owns its block and queue access is serialized through destruction.
            unsafe {
                dkQueueWaitIdle(c.queue);
                q.idle();
                dkSwapchainDestroy(c.dk);
                dkMemBlockDestroy(c.memory);
            }
        }
        *self.acquired_slot.lock() = None;
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: The last surface owner can drain and destroy the swapchain exclusively.
        unsafe { self.release() };
    }
}

unsafe fn run_once(shared: &Shared, record: impl FnOnce(DkCmdBuf)) -> Result<(), hal::SurfaceError> {
    const SIZE: u32 = DK_MEMBLOCK_ALIGNMENT;
    // SAFETY: The temporary block is page aligned and allocated on the retained device.
    let Some(memory) = (unsafe {
        mem_block(
            shared.device,
            SIZE,
            DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached,
        )
    }) else {
        return Err(hal::SurfaceError::Device(hal::DeviceError::OutOfMemory));
    };
    let maker = DkCmdBufMaker::defaults(shared.device);
    // SAFETY: The device is live and the maker has no borrowed callback data.
    let cmd = unsafe { dkCmdBufCreate(&maker) };
    if cmd.is_null() {
        // SAFETY: No list retained a reference to the temporary block.
        unsafe { dkMemBlockDestroy(memory) };
        return Err(hal::SurfaceError::Device(hal::DeviceError::OutOfMemory));
    }
    // SAFETY: The recording block is retained through submission and the synchronous idle wait.
    unsafe {
        dkCmdBufAddMemory(cmd, memory, 0, SIZE);
        record(cmd);
        let list = dkCmdBufFinishList(cmd);
        let mut q = shared.lock_queue();
        dkQueueSubmitCommands(shared.queue, list);
        dkQueueWaitIdle(shared.queue);
        q.idle();
        dkCmdBufDestroy(cmd);
        dkMemBlockDestroy(memory);
    }
    Ok(())
}

unsafe fn fill_start(shared: &Shared, images: &[DkImage], extent: wgt::Extent3d) -> Result<(), hal::SurfaceError> {
    // SAFETY: The views and clear values remain live during recording and the images until queue idle.
    unsafe {
        run_once(shared, |cmd| {
            let (width, height) = (extent.width, extent.height);
            let write_all = DkColorWriteState::default();
            dkCmdBufBindColorWriteState(cmd, &write_all);
            dkCmdBufSetScissors(
                cmd,
                0,
                &DkScissor {
                    x: 0,
                    y: 0,
                    width,
                    height,
                },
                1,
            );
            for image in images {
                let view = DkImageView::defaults(image);
                let colors = [core::ptr::from_ref(&view)];
                let clear = [0.0f32, 0.0, 0.0, 1.0];
                dkCmdBufBindRenderTargets(cmd, colors.as_ptr(), 1, ptr::null());
                dkCmdBufClearColor(cmd, 0, DkColorMask_RGBA, clear.as_ptr().cast());
            }
        })
    }
}

// External constraint: wgpu-hal trait signatures include parameters that deko3d does not consume.
#[allow(unused_variables)]
impl hal::Surface for Surface {
    type A = Api;

    unsafe fn configure(&self, device: &Device, config: &hal::SurfaceConfiguration) -> Result<(), hal::SurfaceError> {
        // SAFETY: The HAL requires all previously acquired surface textures to be retired before reconfiguration.
        unsafe { self.release() };
        if self.window.is_null() {
            return Err(hal::SurfaceError::Other("expected libnx window"));
        }
        let dk = device.shared.device;
        let format = conv::dk_format(config.format).ok_or(hal::SurfaceError::Other("format"))?;

        let mut maker = DkImageLayoutMaker::defaults(dk);
        maker.flags = DkImageFlags_UsageRender | DkImageFlags_UsagePresent | DkImageFlags_HwCompression;
        maker.format = format;
        maker.dimensions = [config.extent.width, config.extent.height, 1];
        let mut layout = DkImageLayout::default();
        // SAFETY: The device and validated display dimensions meet the presentable layout contract.
        unsafe { dkImageLayoutInitialize(&mut layout, &maker) };
        // SAFETY: The queried layout was initialized for this swapchain.
        let alignment = unsafe { dkImageLayoutGetAlignment(&layout) } as u64;
        // SAFETY: The queried layout was initialized for this swapchain.
        let size = align_up(unsafe { dkImageLayoutGetSize(&layout) }, alignment.max(1));

        let count = (config.maximum_frame_latency + 1).clamp(2, 3);
        let total = align_up(size * count as u64, DK_MEMBLOCK_ALIGNMENT as u64);
        let total = u32::try_from(total).map_err(|_| hal::SurfaceError::Outdated)?;
        // SAFETY: The allocation is page aligned and covers every image in the chain.
        let memory = unsafe { mem_block(dk, total, DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image) }
            .ok_or(hal::SurfaceError::Device(hal::DeviceError::OutOfMemory))?;

        let mut images = vec![DkImage::default(); count as usize];
        for (i, image) in images.iter_mut().enumerate() {
            // SAFETY: Each image occupies a separate aligned range retained by the swapchain.
            unsafe { dkImageInitialize(image, &layout, memory, (i as u64 * size) as u32) };
        }
        // SAFETY: The initialization command completes before the swapchain takes ownership of the images.
        unsafe { fill_start(&device.shared, &images, config.extent)? };
        let pointers: Vec<*const DkImage> = images.iter().map(ptr::from_ref).collect();
        let sm = DkSwapchainMaker::defaults(dk, self.window, pointers.as_ptr(), count);
        // SAFETY: The window, pointer array and images remain live during creation.
        let swapchain = unsafe { dkSwapchainCreate(&sm) };
        if swapchain.is_null() {
            // SAFETY: Swapchain creation failed before ownership of its image memory was transferred.
            unsafe { dkMemBlockDestroy(memory) };
            return Err(hal::SurfaceError::Other("dkSwapchainCreate"));
        }
        let interval = if config.present_mode == wgt::PresentMode::Immediate {
            0
        } else {
            1
        };
        // SAFETY: The swapchain is live and interval is either zero or one.
        unsafe { dkSwapchainSetSwapInterval(swapchain, interval) };
        *self.swapchain.lock() = Some(Swapchain {
            dk: swapchain,
            memory,
            _shared: device.shared.clone(),
            images,
            queue: device.shared.queue,
            format: config.format,
        });
        Ok(())
    }

    unsafe fn unconfigure(&self, device: &Device) {
        // SAFETY: The HAL has retired all acquired textures before unconfigure.
        unsafe { self.release() };
    }

    unsafe fn acquire_texture(
        &self,
        timeout: Option<Duration>,
        _fence: &Fence,
    ) -> Result<hal::AcquiredSurfaceTexture<Api>, hal::SurfaceError> {
        let guard = self.swapchain.lock();
        let c = guard.as_ref().ok_or(hal::SurfaceError::Outdated)?;
        let mut acquired_slot = self.acquired_slot.lock();
        if acquired_slot.is_some() {
            return Err(hal::SurfaceError::Other("surface texture already acquired"));
        }
        let slot = {
            let mut q = c._shared.lock_queue();
            q.reclaim();
            q.add(FLUSH_ENTRIES);
            // SAFETY: The locked swapchain and queue belong to the same live device.
            unsafe { dkQueueAcquireImage(c.queue, c.dk) }
        };
        if slot < 0 || slot as usize >= c.images.len() {
            let _ = timeout;
            return Err(hal::SurfaceError::Timeout);
        }
        *acquired_slot = Some(slot);
        Ok(hal::AcquiredSurfaceTexture {
            texture: Texture {
                image: Box::new(c.images[slot as usize]),
                mem_block: None,
                _shared: None,
                format: c.format,
                samples: 1,
                is_3d: false,
                layers: 1,
                slot: Some(slot),
            },
            suboptimal: false,
        })
    }

    unsafe fn discard_texture(&self, texture: Texture) {
        let Some(slot) = texture.slot else {
            return;
        };
        let guard = self.swapchain.lock();
        let Some(c) = guard.as_ref() else {
            return;
        };
        let mut acquired_slot = self.acquired_slot.lock();
        if acquired_slot.as_ref() == Some(&slot) {
            let mut q = c._shared.lock_queue();
            q.add(FLUSH_ENTRIES);
            // SAFETY: The discarded slot is still acquired and belongs to this locked swapchain.
            // A queue in error state rejects present with a fatal deko3d error; just release local ownership.
            let present_queue = unsafe { !dkQueueIsInErrorState(c.queue) };
            if present_queue {
                // SAFETY: present_queue confirms the locked swapchain's queue is live and not in error state.
                unsafe {
                    dkQueuePresentImage(c.queue, c.dk, slot);
                    dkQueueFlush(c.queue);
                }
            }
            *acquired_slot = None;
        }
    }
}

#[derive(Debug)]
pub(crate) struct Swapchain {
    pub(crate) dk: DkSwapchain,
    pub(crate) memory: DkMemBlock,
    pub(crate) _shared: Arc<Shared>,
    pub(crate) images: Vec<DkImage>,
    pub(crate) queue: DkQueue,
    pub(crate) format: wgt::TextureFormat,
}

#[derive(Debug)]
pub struct Surface {
    pub(crate) window: *mut c_void,
    pub(crate) swapchain: Mutex<Option<Swapchain>>,
    pub(crate) acquired_slot: Mutex<Option<i32>>,
}

// SAFETY: libnx owns the process-wide NWindow for the entire surface lifetime.
unsafe impl Send for Surface {}
// SAFETY: Swapchain and acquisition operations are serialized and retain the device through release.
unsafe impl Sync for Surface {}
