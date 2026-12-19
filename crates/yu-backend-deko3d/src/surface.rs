use core::ffi::c_void;
use core::ptr;
use core::time::Duration;
use std::boxed::Box;
use std::sync::Arc;
use std::vec::Vec;

use parking_lot::Mutex;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::Api;
use crate::DkCmdBuf;
use crate::align_up;
use crate::conv;
use crate::device::Device;
use crate::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::ffi::DkCmdBufMaker;
use crate::ffi::DkColorMask_RGBA;
use crate::ffi::DkColorWriteState;
use crate::ffi::DkFence;
use crate::ffi::DkImage;
use crate::ffi::DkImageFlags_HwCompression;
use crate::ffi::DkImageFlags_UsagePresent;
use crate::ffi::DkImageFlags_UsageRender;
use crate::ffi::DkImageLayout;
use crate::ffi::DkImageLayoutMaker;
use crate::ffi::DkImageView;
use crate::ffi::DkMemBlock;
use crate::ffi::DkMemBlockFlags_CpuUncached;
use crate::ffi::DkMemBlockFlags_GpuCached;
use crate::ffi::DkMemBlockFlags_Image;
use crate::ffi::DkQueue;
use crate::ffi::DkScissor;
use crate::ffi::DkSwapchain;
use crate::ffi::DkSwapchainMaker;
use crate::ffi::dkCmdBufAddMemory;
use crate::ffi::dkCmdBufBindColorWriteState;
use crate::ffi::dkCmdBufCreate;
use crate::ffi::dkCmdBufDestroy;
use crate::ffi::dkCmdBufFinishList;
use crate::ffi::dkCmdBufSetScissors;
use crate::ffi::dkImageInitialize;
use crate::ffi::dkImageLayoutGetAlignment;
use crate::ffi::dkImageLayoutGetSize;
use crate::ffi::dkImageLayoutInitialize;
use crate::ffi::dkMemBlockDestroy;
use crate::ffi::dkQueueAcquireImage;
use crate::ffi::dkQueueSubmitCommands;
use crate::ffi::dkQueueWaitIdle;
use crate::ffi::dkSwapchainCreate;
use crate::ffi::dkSwapchainDestroy;
use crate::ffi::dkSwapchainSetSwapInterval;
use crate::inline::dkCmdBufBindRenderTarget;
use crate::inline::dkCmdBufClearColorFloat;
use crate::inline::dkCmdBufMakerDefaults;
use crate::inline::dkColorWriteStateDefaults;
use crate::inline::dkImageLayoutMakerDefaults;
use crate::inline::dkImageViewDefaults;
use crate::inline::dkSwapchainMakerDefaults;
use crate::mem_block;
use crate::queue::Fence;
use crate::shared::FLUSH_ENTRIES;
use crate::shared::Shared;
use crate::stats;
use crate::texture::Texture;

impl Surface {
    unsafe fn release(&self) {
        if let Some(c) = self.swapchain.lock().take() {
            let mut q = c._shared.lock_queue();
            q.idle();
            unsafe {
                dkQueueWaitIdle(c.queue);
                dkSwapchainDestroy(c.dk);
                dkMemBlockDestroy(c.memory);
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe { self.release() };
    }
}

unsafe fn run_once(shared: &Shared, record: impl FnOnce(DkCmdBuf)) {
    const SIZE: u32 = DK_MEMBLOCK_ALIGNMENT;
    let Some(memory) = (unsafe {
        mem_block(
            shared.device,
            SIZE,
            DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached,
        )
    }) else {
        return;
    };
    let mut maker = unsafe { core::mem::zeroed::<DkCmdBufMaker>() };
    unsafe { dkCmdBufMakerDefaults(&mut maker, shared.device) };
    let cmd = unsafe { dkCmdBufCreate(&maker) };
    if !cmd.is_null() {
        unsafe {
            dkCmdBufAddMemory(cmd, memory, 0, SIZE);
            record(cmd);
            let list = dkCmdBufFinishList(cmd);
            let mut q = shared.lock_queue();
            dkQueueSubmitCommands(shared.queue, list);
            dkQueueWaitIdle(shared.queue);
            q.idle();
            dkCmdBufDestroy(cmd);
        }
    }
    unsafe { dkMemBlockDestroy(memory) };
}

unsafe fn fill_start(shared: &Shared, images: &[DkImage], extent: wgt::Extent3d) {
    unsafe {
        run_once(shared, |cmd| {
            let (width, height) = (extent.width, extent.height);
            let mut write_all = core::mem::zeroed::<DkColorWriteState>();
            dkColorWriteStateDefaults(&mut write_all);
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
                let mut view = core::mem::zeroed::<DkImageView>();
                dkImageViewDefaults(&mut view, image);
                dkCmdBufBindRenderTarget(cmd, &view, ptr::null());
                dkCmdBufClearColorFloat(cmd, 0, DkColorMask_RGBA, 0.0, 0.0, 0.0, 1.0);
            }
        })
    }
}

// External constraint: wgpu-hal trait signatures include parameters that deko3d does not consume.
#[allow(unused_variables)]
impl hal::Surface for Surface {
    type A = Api;

    unsafe fn configure(&self, device: &Device, config: &hal::SurfaceConfiguration) -> Result<(), hal::SurfaceError> {
        unsafe { self.release() };
        let dk = device.shared.device;
        let format = conv::dk_format(config.format).ok_or(hal::SurfaceError::Other("format"))?;

        let mut maker = unsafe { core::mem::zeroed::<DkImageLayoutMaker>() };
        unsafe { dkImageLayoutMakerDefaults(&mut maker, dk) };
        maker.flags = DkImageFlags_UsageRender | DkImageFlags_UsagePresent | DkImageFlags_HwCompression;
        maker.format = format;
        maker.dimensions = [config.extent.width, config.extent.height, 1];
        let mut layout = unsafe { core::mem::zeroed::<DkImageLayout>() };
        unsafe { dkImageLayoutInitialize(&mut layout, &maker) };
        let alignment = unsafe { dkImageLayoutGetAlignment(&layout) } as u64;
        let size = align_up(unsafe { dkImageLayoutGetSize(&layout) }, alignment.max(1));

        let count = (config.maximum_frame_latency + 1).clamp(2, 3);
        let total = align_up(size * count as u64, DK_MEMBLOCK_ALIGNMENT as u64);
        let total = u32::try_from(total).map_err(|_| hal::SurfaceError::Outdated)?;
        let memory = unsafe { mem_block(dk, total, DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image) }
            .ok_or(hal::SurfaceError::Device(hal::DeviceError::OutOfMemory))?;

        let mut images = vec![unsafe { core::mem::zeroed::<DkImage>() }; count as usize];
        for (i, image) in images.iter_mut().enumerate() {
            unsafe { dkImageInitialize(image, &layout, memory, (i as u64 * size) as u32) };
        }
        unsafe { fill_start(&device.shared, &images, config.extent) };
        let pointers: Vec<*const DkImage> = images.iter().map(ptr::from_ref).collect();
        let mut sm = unsafe { core::mem::zeroed::<DkSwapchainMaker>() };
        unsafe { dkSwapchainMakerDefaults(&mut sm, dk, self.window, pointers.as_ptr(), count) };
        let swapchain = unsafe { dkSwapchainCreate(&sm) };
        if swapchain.is_null() {
            unsafe { dkMemBlockDestroy(memory) };
            return Err(hal::SurfaceError::Other("dkSwapchainCreate"));
        }
        let interval = if config.present_mode == wgt::PresentMode::Immediate {
            0
        } else {
            1
        };
        unsafe { dkSwapchainSetSwapInterval(swapchain, interval) };
        *self.swapchain.lock() = Some(Swapchain {
            dk: swapchain,
            memory,
            _shared: device.shared.clone(),
            images,
            queue: device.shared.queue,
            format: config.format,
            last_frame: None,
        });
        Ok(())
    }

    unsafe fn unconfigure(&self, device: &Device) {
        unsafe { self.release() };
    }

    unsafe fn acquire_texture(
        &self,
        timeout: Option<Duration>,
        fence: &Fence,
    ) -> Result<hal::AcquiredSurfaceTexture<Api>, hal::SurfaceError> {
        let guard = self.swapchain.lock();
        let c = guard.as_ref().ok_or(hal::SurfaceError::Outdated)?;
        let slot = {
            let mut q = c._shared.lock_queue();
            q.add(FLUSH_ENTRIES);
            let started = stats::ticks();
            let slot = unsafe { dkQueueAcquireImage(c.queue, c.dk) };
            stats::ACQUIRE_TICKS.fetch_add(stats::ticks() - started, core::sync::atomic::Ordering::Relaxed);
            slot
        };
        if slot < 0 {
            return Err(hal::SurfaceError::Lost);
        }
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

    unsafe fn discard_texture(&self, texture: Texture) {}
}

#[derive(Debug)]
pub(crate) struct Swapchain {
    pub(crate) dk: DkSwapchain,
    pub(crate) memory: DkMemBlock,
    pub(crate) _shared: Arc<Shared>,
    pub(crate) images: Vec<DkImage>,
    pub(crate) queue: DkQueue,
    pub(crate) format: wgt::TextureFormat,
    pub(crate) last_frame: Option<Box<DkFence>>,
}

#[derive(Debug)]
pub struct Surface {
    pub(crate) window: *mut c_void,
    pub(crate) swapchain: Mutex<Option<Swapchain>>,
}

unsafe impl Send for Surface {}
unsafe impl Sync for Surface {}
