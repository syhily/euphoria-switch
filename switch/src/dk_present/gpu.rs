#[cfg(feature = "gpu-probe")]
mod probe;

use core::ffi::c_void;
use core::ptr;

use yu_render::core::Surface;

use crate::cursor_baked;
use crate::cursor_overlay::CursorGeometry;
use crate::cursor_overlay::overlay_viewport;
use crate::dk_present::dksh::parse_dksh_header;
use crate::dk_present::ffi;
use crate::dk_present::geometry::QuadRect;
use crate::dk_present::geometry::letterbox_rect;
use crate::dk_present::geometry::premultiply_rgba;

const FRAME_SLOTS: usize = 3;
const SWAPCHAIN_IMAGES: usize = 3;
const CMD_MEMBLOCK_SIZE: u32 = 1024 * 1024;
const CODE_BYTES: u32 = if cfg!(feature = "gpu-probe") {
    256 * 1024
} else {
    64 * 1024
};
const SCRATCH_BYTES: u32 = if cfg!(feature = "gpu-probe") { 4096 } else { 2048 };
const DESC_POOL_BYTES: u32 = 4096;
const NUM_IMAGE_DESCRIPTORS: u32 = 16;
const NUM_SAMPLER_DESCRIPTORS: u32 = 4;
const SAMPLER_DESC_ID_LINEAR: u32 = 0;
const ARROW_DESC_ID: u32 = 3;
const HAND_DESC_ID: u32 = 4;

const VERT_DKSH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/present.vert.dksh"));
const FRAG_DKSH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/present.frag.dksh"));
const ARROW_RGBA_RAW: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/arrow.rgba"));
const HAND_RGBA_RAW: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hand.rgba"));

unsafe extern "C" {
    fn nwindowGetDefault() -> *mut c_void;
    fn nwindowGetDimensions(win: *mut c_void, w: *mut u32, h: *mut u32) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorKind {
    Arrow,
    Hand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorArgs {
    pub kind: CursorKind,
    pub x: i64,
    pub y: i64,
}

#[derive(Clone, Copy, PartialEq)]
struct CursorDrawState {
    kind: CursorKind,
    rect: QuadRect,
}

pub fn window_size() -> (u32, u32) {
    // SAFETY: nwindowGetDefault returns the libnx process singleton NWindow or null; w and h are valid stack u32
    // pointers.
    unsafe {
        let win = nwindowGetDefault();
        if win.is_null() {
            return (1280, 720);
        }
        let mut w = 1280u32;
        let mut h = 720u32;
        if nwindowGetDimensions(win, &mut w, &mut h) == 0 && w > 0 && h > 0 {
            (w, h)
        } else {
            (1280, 720)
        }
    }
}

fn align_up(value: u32, alignment: u32) -> u32 {
    (value + alignment - 1) & !(alignment - 1)
}

struct GpuImage {
    image: ffi::DkImage,
    mem: ffi::DkMemBlock,
    owns_mem: bool,
    width: u32,
    height: u32,
}

impl GpuImage {
    fn new_texture(device: ffi::DkDevice, width: u32, height: u32) -> Result<Self, String> {
        Self::allocate(device, width, height, ffi::DkImageFormat_RGBA8_Unorm, 0)
    }

    fn allocate(
        device: ffi::DkDevice,
        width: u32,
        height: u32,
        format: ffi::DkImageFormat,
        flags: u32,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err(format!("invalid scene texture size {width}x{height}"));
        }
        let lm = ffi::DkImageLayoutMaker {
            device,
            type_: ffi::DkImageType_2D,
            flags,
            format,
            msMode: ffi::DkMsMode_1x,
            dimensions: [width, height, 1],
            mipLevels: 1,
            stride: ffi::DkImageLayoutStride { pitchStride: 0 },
        };
        let mut layout = ffi::DkImageLayout::default();
        // SAFETY: dkImageLayoutInitialize writes into the 128-byte 8-aligned layout storage from a live device and
        // maker
        unsafe {
            ffi::dkImageLayoutInitialize(&mut layout, &lm);
        }
        // SAFETY: layout was initialized by dkImageLayoutInitialize on the preceding line
        let raw_size = unsafe { ffi::dkImageLayoutGetSize(&layout) };
        // SAFETY: layout was initialized by dkImageLayoutInitialize above
        let alignment = (unsafe { ffi::dkImageLayoutGetAlignment(&layout) }).max(ffi::DK_MEMBLOCK_ALIGNMENT);
        if raw_size == 0 || raw_size > u64::from(u32::MAX) - u64::from(alignment) {
            return Err(format!("scene image layout size out of range: {raw_size}"));
        }
        let size = align_up(raw_size as u32, alignment);
        // SAFETY: create_mem_block returns an allocated DkMemBlock and dkImageInitialize stores it into image
        let mem = unsafe {
            create_mem_block(
                device,
                size,
                ffi::DkMemBlockFlags_GpuCached | ffi::DkMemBlockFlags_Image,
            )
        }?;
        let mut image = ffi::DkImage::default();
        // SAFETY: image is 128-byte 8-aligned storage, layout is initialized, and mem is a live Image-flagged
        // DkMemBlock.
        unsafe {
            ffi::dkImageInitialize(&mut image, &layout, mem, 0);
        }
        Ok(Self {
            image,
            mem,
            owns_mem: true,
            width,
            height,
        })
    }

    fn view(&self) -> ffi::DkImageView {
        ffi::DkImageView::new(&self.image)
    }

    fn destroy(&mut self) {
        // SAFETY: self.mem is an owned live DkMemBlock and set to null so it is never destroyed twice
        unsafe {
            if self.owns_mem && !self.mem.is_null() {
                ffi::dkMemBlockDestroy(self.mem);
            }
            self.mem = ptr::null_mut();
            self.owns_mem = false;
        }
    }
}

unsafe fn create_mem_block(device: ffi::DkDevice, size: u32, flags: u32) -> Result<ffi::DkMemBlock, String> {
    let aligned = align_up(size.max(1), ffi::DK_MEMBLOCK_ALIGNMENT);
    let maker = ffi::DkMemBlockMaker {
        device,
        size: aligned,
        flags,
        storage: ptr::null_mut(),
    };
    // SAFETY: maker fields are initialized and point to no borrowed storage; libdeko3d allocates the block
    let mem = unsafe { ffi::dkMemBlockCreate(&maker) };
    if mem.is_null() {
        return Err(format!("dkMemBlockCreate failed (size={aligned}, flags={flags:#x})"));
    }
    Ok(mem)
}

struct FrameSlot {
    cmd: ffi::DkCmdBuf,
    cmd_mem: ffi::DkMemBlock,
    fence: ffi::DkFence,
    in_flight: bool,
    scene_tex: GpuImage,
    staging_mem: ffi::DkMemBlock,
    staging_cpu: *mut u8,
    staging_gpu: ffi::DkGpuAddr,
    scene_epoch: u64,
}

impl FrameSlot {
    fn new(device: ffi::DkDevice, width: u32, height: u32) -> Result<Self, String> {
        // SAFETY: device is a live DkDevice and cmd_mem is a 4 KiB-aligned uncached block sized CMD_MEMBLOCK_SIZE
        unsafe {
            let cmd_mem = create_mem_block(
                device,
                CMD_MEMBLOCK_SIZE,
                ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached,
            )?;
            let cm = ffi::DkCmdBufMaker {
                device,
                userData: ptr::null_mut(),
                cbAddMem: None,
            };
            let cmd = ffi::dkCmdBufCreate(&cm);
            if cmd.is_null() {
                ffi::dkMemBlockDestroy(cmd_mem);
                return Err("dkCmdBufCreate failed".into());
            }
            ffi::dkCmdBufAddMemory(cmd, cmd_mem, 0, CMD_MEMBLOCK_SIZE);
            let scene_tex = GpuImage::new_texture(device, width, height)?;
            let staging_len = scene_tex.width as usize * scene_tex.height as usize * 4;
            let staging_size = u32::try_from(staging_len).map_err(|_| "staging buffer size overflow".to_string())?;
            let staging_mem = create_mem_block(
                device,
                staging_size,
                ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached,
            )?;
            let staging_cpu = ffi::dkMemBlockGetCpuAddr(staging_mem).cast::<u8>();
            if staging_cpu.is_null() {
                ffi::dkMemBlockDestroy(staging_mem);
                ffi::dkCmdBufDestroy(cmd);
                ffi::dkMemBlockDestroy(cmd_mem);
                return Err("staging memblock has null CPU address".into());
            }
            let staging_gpu = ffi::dkMemBlockGetGpuAddr(staging_mem);
            Ok(Self {
                cmd,
                cmd_mem,
                fence: ffi::DkFence::default(),
                in_flight: false,
                scene_tex,
                staging_mem,
                staging_cpu,
                staging_gpu,
                scene_epoch: 0,
            })
        }
    }

    fn destroy(&mut self) {
        self.scene_tex.destroy();
        // SAFETY: cmd, staging_mem, cmd_mem and scene_tex memblocks are owned by this slot and each destroyed once
        unsafe {
            if !self.staging_mem.is_null() {
                ffi::dkMemBlockDestroy(self.staging_mem);
                self.staging_mem = ptr::null_mut();
            }
            if !self.cmd.is_null() {
                ffi::dkCmdBufDestroy(self.cmd);
                self.cmd = ptr::null_mut();
            }
            if !self.cmd_mem.is_null() {
                ffi::dkMemBlockDestroy(self.cmd_mem);
                self.cmd_mem = ptr::null_mut();
            }
        }
    }
}

struct Swapchain {
    dk: ffi::DkSwapchain,
    mem: ffi::DkMemBlock,
    images: Vec<GpuImage>,
    width: u32,
    height: u32,
}

impl Swapchain {
    fn create(device: ffi::DkDevice, window: *mut c_void, width: u32, height: u32) -> Result<Self, String> {
        // SAFETY: device is live, window is the libnx default NWindow, and images match the layout format and
        // dimensions
        unsafe {
            let lm = ffi::DkImageLayoutMaker {
                device,
                type_: ffi::DkImageType_2D,
                flags: ffi::DkImageFlags_UsageRender | ffi::DkImageFlags_UsagePresent | ffi::DkImageFlags_HwCompression,
                format: ffi::DkImageFormat_RGBA8_Unorm,
                msMode: ffi::DkMsMode_1x,
                dimensions: [width, height, 1],
                mipLevels: 1,
                stride: ffi::DkImageLayoutStride { pitchStride: 0 },
            };
            let mut layout = ffi::DkImageLayout::default();
            ffi::dkImageLayoutInitialize(&mut layout, &lm);
            let raw_size = ffi::dkImageLayoutGetSize(&layout);
            let alignment = ffi::dkImageLayoutGetAlignment(&layout).max(ffi::DK_MEMBLOCK_ALIGNMENT);
            if raw_size == 0 || raw_size > u64::from(u32::MAX) {
                return Err(format!("swapchain image size out of range: {raw_size}"));
            }
            let stride_bytes = align_up(raw_size as u32, alignment);
            let total = stride_bytes
                .checked_mul(SWAPCHAIN_IMAGES as u32)
                .ok_or_else(|| "swapchain memblock size overflow".to_string())?;
            let mem = create_mem_block(
                device,
                total,
                ffi::DkMemBlockFlags_GpuCached | ffi::DkMemBlockFlags_Image,
            )?;
            let mut images = Vec::with_capacity(SWAPCHAIN_IMAGES);
            for i in 0..SWAPCHAIN_IMAGES {
                let mut image = ffi::DkImage::default();
                ffi::dkImageInitialize(&mut image, &layout, mem, i as u32 * stride_bytes);
                images.push(GpuImage {
                    image,
                    mem: ptr::null_mut(),
                    owns_mem: false,
                    width,
                    height,
                });
            }
            let ptrs: Vec<*const ffi::DkImage> = images.iter().map(|i| ptr::from_ref(&i.image)).collect();
            let sm = ffi::DkSwapchainMaker {
                device,
                nativeWindow: window,
                pImages: ptrs.as_ptr(),
                numImages: ptrs.len() as u32,
            };
            let dk = ffi::dkSwapchainCreate(&sm);
            if dk.is_null() {
                ffi::dkMemBlockDestroy(mem);
                return Err("dkSwapchainCreate failed".into());
            }
            ffi::dkSwapchainSetSwapInterval(dk, 1);
            Ok(Self {
                dk,
                mem,
                images,
                width,
                height,
            })
        }
    }

    fn destroy(&mut self) {
        // SAFETY: dk is a live DkSwapchain created from mem, which outlives dk here; both handles are cleared after
        // release
        unsafe {
            if !self.dk.is_null() {
                ffi::dkSwapchainDestroy(self.dk);
                self.dk = ptr::null_mut();
            }
            if !self.mem.is_null() {
                ffi::dkMemBlockDestroy(self.mem);
                self.mem = ptr::null_mut();
            }
        }
    }
}

pub struct DkPresenter {
    device: ffi::DkDevice,
    queue: ffi::DkQueue,
    window: *mut c_void,
    code_mem: ffi::DkMemBlock,
    desc_mem: ffi::DkMemBlock,
    sampler_mem: ffi::DkMemBlock,
    desc_gpu: ffi::DkGpuAddr,
    sampler_gpu: ffi::DkGpuAddr,
    vs: ffi::DkShader,
    fs: ffi::DkShader,
    arrow: GpuImage,
    hand: GpuImage,
    slots: Vec<FrameSlot>,
    next_slot: usize,
    scene_epoch: u64,
    swapchain: Option<Swapchain>,
    presented_frame: Option<PresentedFrame>,
}

#[derive(Clone, Copy, PartialEq)]
struct PresentedFrame {
    out_w: u32,
    out_h: u32,
    scene_rect: QuadRect,
    cursor: Option<CursorDrawState>,
}

impl DkPresenter {
    pub fn new(initial_scene: (u32, u32)) -> Result<Self, String> {
        // SAFETY: nwindowGetDefault returns the process singleton NWindow or null, handled before use
        let window = unsafe { nwindowGetDefault() };
        if window.is_null() {
            return Err("nwindowGetDefault returned null".into());
        }
        unsafe extern "C" fn debug_cb(
            _user: *mut c_void,
            context: *const core::ffi::c_char,
            result: ffi::DkResult,
            message: *const core::ffi::c_char,
        ) {
            // SAFETY: win is non-null from nwindowGetDefault and w/h are valid stack u32 pointers
            unsafe {
                let ctx = if context.is_null() {
                    "deko3d"
                } else {
                    core::ffi::CStr::from_ptr(context).to_str().unwrap_or("deko3d")
                };
                let msg = if message.is_null() {
                    ""
                } else {
                    core::ffi::CStr::from_ptr(message).to_str().unwrap_or("")
                };
                log::error!("deko3d debug ({ctx}, {result:?}): {msg}");
            }
        }

        let dm = ffi::DkDeviceMaker {
            userData: ptr::null_mut(),
            cbDebug: Some(debug_cb),
            cbAlloc: None,
            cbFree: None,
            flags: ffi::DkDeviceFlags_DepthZeroToOne | ffi::DkDeviceFlags_OriginUpperLeft,
        };
        // SAFETY: dm is a valid DkDeviceMaker initialized for deko3d 0.5.0
        let device = unsafe { ffi::dkDeviceCreate(&dm) };
        if device.is_null() {
            return Err("dkDeviceCreate failed".into());
        }
        let qm = ffi::DkQueueMaker {
            device,
            flags: ffi::DkQueueFlags_Graphics | ffi::DkQueueFlags_Compute | ffi::DkQueueFlags_MediumPrio,
            commandMemorySize: ffi::DK_QUEUE_MIN_CMDMEM_SIZE,
            flushThreshold: ffi::DK_QUEUE_MIN_CMDMEM_SIZE / 8,
            perWarpScratchMemorySize: SCRATCH_BYTES.next_multiple_of(ffi::DK_PER_WARP_SCRATCH_MEM_ALIGNMENT),
            maxConcurrentComputeJobs: ffi::DK_DEFAULT_MAX_COMPUTE_CONCURRENT_JOBS,
        };
        // SAFETY: qm is a valid DkQueueMaker referencing the live device with queue memory bounds met
        let queue = unsafe { ffi::dkQueueCreate(&qm) };
        if queue.is_null() {
            // SAFETY: queue creation failed so queue is not used and device is a live DkDevice destroyed once
            unsafe { ffi::dkDeviceDestroy(device) };
            return Err("dkQueueCreate failed".into());
        }

        let mut arrow = match Self::create_static_texture(
            device,
            queue,
            cursor_baked::ARROW_SRC_W,
            cursor_baked::ARROW_SRC_H,
            ARROW_RGBA_RAW,
            cursor_baked::ARROW_ROW_BYTES as usize,
        ) {
            Ok(t) => t,
            Err(e) => {
                // SAFETY: arrow upload failed without leaving GPU work in flight, so queue and device are idle and
                // destroyed once.
                unsafe {
                    ffi::dkQueueDestroy(queue);
                    ffi::dkDeviceDestroy(device);
                }
                return Err(e);
            }
        };
        let hand = match Self::create_static_texture(
            device,
            queue,
            cursor_baked::HAND_SRC_W,
            cursor_baked::HAND_SRC_H,
            HAND_RGBA_RAW,
            cursor_baked::HAND_ROW_BYTES as usize,
        ) {
            Ok(t) => t,
            Err(e) => {
                arrow.destroy();
                // SAFETY: arrow texture was already destroyed and GPU uploads completed, so queue and device are idle.
                unsafe {
                    ffi::dkQueueDestroy(queue);
                    ffi::dkDeviceDestroy(device);
                }
                return Err(e);
            }
        };

        let mut presenter = Self {
            device,
            queue,
            window,
            code_mem: ptr::null_mut(),
            desc_mem: ptr::null_mut(),
            sampler_mem: ptr::null_mut(),
            desc_gpu: 0,
            sampler_gpu: 0,
            vs: ffi::DkShader::default(),
            fs: ffi::DkShader::default(),
            arrow,
            hand,
            slots: Vec::new(),
            next_slot: 0,
            scene_epoch: 1,
            swapchain: None,
            presented_frame: None,
        };
        presenter.init_gpu_resources(initial_scene.0, initial_scene.1)?;
        Ok(presenter)
    }

    fn create_static_texture(
        device: ffi::DkDevice,
        queue: ffi::DkQueue,
        width: u32,
        height: u32,
        raw: &[u8],
        row_bytes: usize,
    ) -> Result<GpuImage, String> {
        let mut tex = GpuImage::new_texture(device, width, height)?;
        let premul = premultiply_rgba(raw, width, height, row_bytes);
        // SAFETY: device and queue are live handles and pixels slices outlive the synchronous upload.
        let result = unsafe { upload_initial_pixels(device, queue, &tex, &premul) };
        if let Err(e) = result {
            tex.destroy();
            return Err(e);
        }
        Ok(tex)
    }

    fn init_gpu_resources(&mut self, scene_w: u32, scene_h: u32) -> Result<(), String> {
        // SAFETY: device and queue handles are live and command list recording uses owned memblocks until fence/idle
        // completion
        unsafe {
            self.code_mem = create_mem_block(
                self.device,
                CODE_BYTES,
                ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached | ffi::DkMemBlockFlags_Code,
            )?;
            let mut used = 0u32;
            self.vs = load_shader(self.code_mem, &mut used, VERT_DKSH, "present.vert")?;
            self.fs = load_shader(self.code_mem, &mut used, FRAG_DKSH, "present.frag")?;

            self.desc_mem = create_mem_block(
                self.device,
                DESC_POOL_BYTES,
                ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached,
            )?;
            self.sampler_mem = create_mem_block(
                self.device,
                DESC_POOL_BYTES,
                ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached,
            )?;
            self.desc_gpu = ffi::dkMemBlockGetGpuAddr(self.desc_mem);
            self.sampler_gpu = ffi::dkMemBlockGetGpuAddr(self.sampler_mem);

            let linear = ffi::DkSampler::default();
            let sampler_base = ffi::dkMemBlockGetCpuAddr(self.sampler_mem).cast::<ffi::DkSamplerDescriptor>();
            if sampler_base.is_null() {
                return Err("sampler descriptor pool CPU address null".into());
            }
            let mut sd = ffi::DkSamplerDescriptor::default();
            ffi::dkSamplerDescriptorInitialize(&mut sd, &linear);
            ptr::copy_nonoverlapping(&sd, sampler_base.add(SAMPLER_DESC_ID_LINEAR as usize), 1);

            let arrow_view = self.arrow.view();
            let hand_view = self.hand.view();
            self.write_image_descriptor(ARROW_DESC_ID, &arrow_view);
            self.write_image_descriptor(HAND_DESC_ID, &hand_view);

            for i in 0..FRAME_SLOTS {
                let slot = FrameSlot::new(self.device, scene_w, scene_h)?;
                let view = slot.scene_tex.view();
                self.write_image_descriptor(i as u32, &view);
                self.slots.push(slot);
            }
            let (w, h) = window_size();
            self.swapchain = Some(Swapchain::create(self.device, self.window, w, h)?);
        }
        Ok(())
    }

    fn write_image_descriptor(&self, id: u32, view: &ffi::DkImageView) {
        // SAFETY: desc_mem is 4096 bytes and holds 16 32-byte descriptors at 32-byte stride; callers pass id < 16 with
        // live view.
        unsafe {
            let base = ffi::dkMemBlockGetCpuAddr(self.desc_mem).cast::<ffi::DkImageDescriptor>();
            if !base.is_null() {
                ffi::dkImageDescriptorInitialize(base.add(id as usize), view, false, false);
            }
        }
    }

    fn rebuild_scene_slots(&mut self, width: u32, height: u32) -> Result<(), String> {
        // SAFETY: base points to desc_mem allocated with DESC_POOL_BYTES >= 16 * 32 bytes, and id <
        // NUM_IMAGE_DESCRIPTORS
        unsafe {
            ffi::dkQueueWaitIdle(self.queue);
        }
        for i in 0..self.slots.len() {
            self.slots[i].destroy();
            let slot = FrameSlot::new(self.device, width, height)?;
            let view = slot.scene_tex.view();
            self.write_image_descriptor(i as u32, &view);
            self.slots[i] = slot;
        }
        self.scene_epoch = self.scene_epoch.wrapping_add(1);
        self.presented_frame = None;
        Ok(())
    }

    fn rebuild_swapchain(&mut self, w: u32, h: u32) -> Result<(), String> {
        // SAFETY: queue is live and all slot staging, textures, and command memory are quiescent after wait_idle
        unsafe {
            ffi::dkQueueWaitIdle(self.queue);
        }
        for slot in &mut self.slots {
            slot.in_flight = false;
            slot.scene_epoch = 0;
        }
        if let Some(mut sc) = self.swapchain.take() {
            sc.destroy();
        }
        self.swapchain = Some(Swapchain::create(self.device, self.window, w, h)?);
        self.presented_frame = None;
        Ok(())
    }

    pub fn present(
        &mut self,
        surface: &Surface,
        cursor: Option<CursorArgs>,
        scene_changed: bool,
    ) -> Result<bool, String> {
        // SAFETY: self.queue is a live DkQueue created in new and owned by self.
        unsafe {
            if ffi::dkQueueIsInErrorState(self.queue) {
                return Err("deko3d queue entered error state".into());
            }
        }
        if surface.width == 0 || surface.height == 0 {
            return Ok(false);
        }
        let tight_bytes = surface.width as usize * surface.height as usize * 4;
        if surface.rgba.len() < tight_bytes {
            return Err("surface rgba buffer shorter than width*height*4".into());
        }

        if self
            .slots
            .first()
            .is_none_or(|s| s.scene_tex.width != surface.width || s.scene_tex.height != surface.height)
        {
            self.rebuild_scene_slots(surface.width, surface.height)?;
        }

        let (out_w, out_h) = window_size();
        let sc_outdated = self
            .swapchain
            .as_ref()
            .is_none_or(|sc| sc.width != out_w || sc.height != out_h);
        if sc_outdated {
            self.rebuild_swapchain(out_w, out_h)?;
        }

        if scene_changed {
            self.scene_epoch = self.scene_epoch.wrapping_add(1);
            if self.scene_epoch == 0 {
                self.scene_epoch = 1;
            }
        }

        let scene_rect = letterbox_rect(out_w, out_h, surface.width, surface.height);
        let cursor_state = cursor.and_then(|c| {
            if scene_rect.is_degenerate() {
                return None;
            }
            let geometry = match c.kind {
                CursorKind::Arrow => CursorGeometry {
                    src_w: cursor_baked::ARROW_SRC_W,
                    src_h: cursor_baked::ARROW_SRC_H,
                    base_height: crate::cursor_overlay::SWITCH_ARROW_BASE_HEIGHT,
                    hotspot: (cursor_baked::ARROW_HOTSPOT_X, cursor_baked::ARROW_HOTSPOT_Y),
                },
                CursorKind::Hand => CursorGeometry {
                    src_w: cursor_baked::HAND_SRC_W,
                    src_h: cursor_baked::HAND_SRC_H,
                    base_height: crate::cursor_overlay::SWITCH_HAND_BASE_HEIGHT,
                    hotspot: (cursor_baked::HAND_HOTSPOT_X, cursor_baked::HAND_HOTSPOT_Y),
                },
            };
            let (x, y, w, h) = overlay_viewport(geometry, (out_w, out_h), (surface.width, surface.height), (c.x, c.y));
            Some(CursorDrawState {
                kind: c.kind,
                rect: QuadRect::new(x, y, w, h),
            })
        });

        let target_idx = self.next_slot % self.slots.len();
        self.next_slot = self.next_slot.wrapping_add(1);

        {
            let slot = &mut self.slots[target_idx];
            if slot.in_flight {
                // SAFETY: slot.in_flight guarantees fence was signaled by dkQueueSignalFence for this slot
                unsafe {
                    ffi::dkFenceWait(&mut slot.fence, -1);
                }
                slot.in_flight = false;
            }
        }

        let needs_upload = self.slots[target_idx].scene_epoch != self.scene_epoch;
        let unchanged = self.presented_frame.is_some_and(|prev| {
            prev.out_w == out_w && prev.out_h == out_h && prev.scene_rect == scene_rect && prev.cursor == cursor_state
        });
        if !needs_upload && unchanged {
            return Ok(false);
        }

        let image_slot = {
            let sc = self.swapchain.as_ref().ok_or_else(|| "swapchain missing".to_string())?;
            // SAFETY: sc.dk is a live swapchain bound to queue and owned by self.swapchain
            let slot = unsafe { ffi::dkQueueAcquireImage(self.queue, sc.dk) };
            if slot < 0 || slot as usize >= sc.images.len() {
                return Err(format!("dkQueueAcquireImage returned invalid slot {slot}"));
            }
            slot
        };

        if needs_upload {
            let slot = &self.slots[target_idx];
            // SAFETY: slot.in_flight guarantees fence was signaled by dkQueueSignalFence for this slot
            unsafe {
                ptr::copy_nonoverlapping(surface.rgba.as_ptr(), slot.staging_cpu, tight_bytes);
            }
        }

        // SAFETY: staging_cpu points to staging_mem holding at least tight_bytes and surface.rgba has >= tight_bytes
        unsafe {
            ffi::dkCmdBufClear(self.slots[target_idx].cmd);
        }
        // SAFETY: slot cmd and swapchain are live and target_idx/image_slot are in bounds.
        let record_res = unsafe {
            self.record_frame(
                target_idx,
                (out_w, out_h),
                image_slot,
                scene_rect,
                &cursor_state,
                needs_upload,
            )
        };
        if let Err(error) = record_res {
            self.rebuild_swapchain(out_w, out_h)?;
            return Err(error);
        }

        // SAFETY: sc.dk is live and target_idx fence is owned exclusively by this slot until next wait
        unsafe {
            let sc = self
                .swapchain
                .as_ref()
                .ok_or_else(|| "swapchain missing before present".to_string())?;
            ffi::dkQueuePresentImage(self.queue, sc.dk, image_slot);
            ffi::dkQueueSignalFence(self.queue, &mut self.slots[target_idx].fence, true);
            ffi::dkQueueFlush(self.queue);
        }
        self.slots[target_idx].in_flight = true;
        self.slots[target_idx].scene_epoch = self.scene_epoch;
        self.presented_frame = Some(PresentedFrame {
            out_w,
            out_h,
            scene_rect,
            cursor: cursor_state,
        });
        Ok(true)
    }

    unsafe fn record_frame(
        &mut self,
        slot_idx: usize,
        out_size: (u32, u32),
        image_slot: i32,
        scene_rect: QuadRect,
        cursor: &Option<CursorDrawState>,
        upload_scene: bool,
    ) -> Result<(), String> {
        let (out_w, out_h) = out_size;
        let cmd = self.slots[slot_idx].cmd;
        // SAFETY: cmd is a live DkCmdBuf backed by this slot's cmd_mem; all views/states/shaders outlive submission
        // within self
        unsafe {
            ffi::dkCmdBufBindImageDescriptorSet(cmd, self.desc_gpu, NUM_IMAGE_DESCRIPTORS);
            ffi::dkCmdBufBindSamplerDescriptorSet(cmd, self.sampler_gpu, NUM_SAMPLER_DESCRIPTORS);
            ffi::dkCmdBufBarrier(cmd, ffi::DkBarrier_None, ffi::DkInvalidateFlags_Descriptors);

            if upload_scene {
                let slot = &self.slots[slot_idx];
                record_copy_to_image(
                    cmd,
                    &slot.scene_tex,
                    slot.staging_gpu,
                    slot.scene_tex.width,
                    slot.scene_tex.height,
                );
                ffi::dkCmdBufBarrier(cmd, ffi::DkBarrier_Full, ffi::DkInvalidateFlags_Image);
            }

            let shaders = [ptr::from_ref(&self.vs), ptr::from_ref(&self.fs)];
            ffi::dkCmdBufBindShaders(
                cmd,
                ffi::DkStageFlag_Vertex | ffi::DkStageFlag_Fragment,
                shaders.as_ptr(),
                2,
            );

            let raster = ffi::rasterizer_state_no_cull();
            ffi::dkCmdBufBindRasterizerState(cmd, &raster);
            let ms = ffi::multisample_state_default();
            ffi::dkCmdBufBindMultisampleState(cmd, &ms);
            let ds = ffi::depth_stencil_state_disabled();
            ffi::dkCmdBufBindDepthStencilState(cmd, &ds);
            let cw = ffi::color_write_state_all();
            ffi::dkCmdBufBindColorWriteState(cmd, &cw);
            let blend = ffi::blend_state_premultiplied();
            ffi::dkCmdBufBindBlendStates(cmd, 0, &blend, 1);

            let attribs = [ffi::DkVtxAttribState { bits: 0 }; 2];
            let bufs = [ffi::DkVtxBufferState { stride: 0, divisor: 0 }];
            ffi::dkCmdBufBindVtxAttribState(cmd, attribs.as_ptr(), 0);
            ffi::dkCmdBufBindVtxBufferState(cmd, bufs.as_ptr(), 0);

            let sc = self
                .swapchain
                .as_ref()
                .ok_or_else(|| "swapchain missing during record".to_string())?;
            let target_img = sc
                .images
                .get(image_slot as usize)
                .ok_or_else(|| format!("swapchain image slot {image_slot} out of range"))?;
            let target_view = target_img.view();
            let color_targets = [ptr::from_ref(&target_view)];
            ffi::dkCmdBufBindRenderTargets(cmd, color_targets.as_ptr(), 1, ptr::null());

            let full_vp = ffi::DkViewport {
                x: 0.0,
                y: 0.0,
                width: out_w as f32,
                height: out_h as f32,
                near: 0.0,
                far: 1.0,
            };
            let full_sc = ffi::DkScissor {
                x: 0,
                y: 0,
                width: out_w,
                height: out_h,
            };
            ffi::dkCmdBufSetViewports(cmd, 0, &full_vp, 1);
            ffi::dkCmdBufSetScissors(cmd, 0, &full_sc, 1);
            let black = [0.0f32, 0.0, 0.0, 1.0];
            ffi::dkCmdBufClearColor(cmd, 0, ffi::DkColorMask_RGBA, black.as_ptr().cast::<c_void>());

            if !scene_rect.is_degenerate() {
                let vp = quad_to_viewport(scene_rect);
                let scissor = quad_to_scissor(scene_rect, out_w, out_h);
                ffi::dkCmdBufSetViewports(cmd, 0, &vp, 1);
                ffi::dkCmdBufSetScissors(cmd, 0, &scissor, 1);
                let color = ffi::color_state();
                ffi::dkCmdBufBindColorState(cmd, &color);
                let handle = ffi::make_texture_handle(slot_idx as u32, SAMPLER_DESC_ID_LINEAR);
                ffi::dkCmdBufBindTextures(cmd, ffi::DkStage_Fragment, 0, &handle, 1);
                ffi::dkCmdBufDraw(cmd, ffi::DkPrimitive_TriangleStrip, 3, 1, 0, 0);
            }

            if let Some(cur) = cursor
                && !cur.rect.is_degenerate()
            {
                let vp = quad_to_viewport(cur.rect);
                let scissor = quad_to_scissor(cur.rect, out_w, out_h);
                ffi::dkCmdBufSetViewports(cmd, 0, &vp, 1);
                ffi::dkCmdBufSetScissors(cmd, 0, &scissor, 1);
                let color = ffi::color_state_blended();
                ffi::dkCmdBufBindColorState(cmd, &color);
                let desc_id = match cur.kind {
                    CursorKind::Arrow => ARROW_DESC_ID,
                    CursorKind::Hand => HAND_DESC_ID,
                };
                let handle = ffi::make_texture_handle(desc_id, SAMPLER_DESC_ID_LINEAR);
                ffi::dkCmdBufBindTextures(cmd, ffi::DkStage_Fragment, 0, &handle, 1);
                ffi::dkCmdBufDraw(cmd, ffi::DkPrimitive_TriangleStrip, 3, 1, 0, 0);
            }

            let list = ffi::dkCmdBufFinishList(cmd);
            if list == 0 {
                return Err("dkCmdBufFinishList returned null list".into());
            }
            ffi::dkQueueSubmitCommands(self.queue, list);
        }
        Ok(())
    }
}

fn quad_to_viewport(r: QuadRect) -> ffi::DkViewport {
    ffi::DkViewport {
        x: r.x,
        y: r.y,
        width: r.w,
        height: r.h,
        near: 0.0,
        far: 1.0,
    }
}

fn quad_to_scissor(r: QuadRect, out_w: u32, out_h: u32) -> ffi::DkScissor {
    let x0 = r.x.max(0.0).floor() as u32;
    let y0 = r.y.max(0.0).floor() as u32;
    let x1 = (r.x + r.w).ceil().max(0.0).min(out_w as f32) as u32;
    let y1 = (r.y + r.h).ceil().max(0.0).min(out_h as f32) as u32;
    ffi::DkScissor {
        x: x0,
        y: y0,
        width: x1.saturating_sub(x0).max(1),
        height: y1.saturating_sub(y0).max(1),
    }
}

unsafe fn upload_initial_pixels(
    device: ffi::DkDevice,
    queue: ffi::DkQueue,
    tex: &GpuImage,
    pixels: &[u8],
) -> Result<(), String> {
    // SAFETY: device is live; staging and command memblocks are created here and destroyed after dkQueueWaitIdle
    // returns.
    unsafe {
        let staging = create_mem_block(
            device,
            pixels.len() as u32,
            ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached,
        )?;
        let dst = ffi::dkMemBlockGetCpuAddr(staging).cast::<u8>();
        if dst.is_null() {
            ffi::dkMemBlockDestroy(staging);
            return Err("cursor staging CPU address null".into());
        }
        ptr::copy_nonoverlapping(pixels.as_ptr(), dst, pixels.len());
        let staging_gpu = ffi::dkMemBlockGetGpuAddr(staging);
        let copy_result = upload_texture_sync(device, queue, tex, staging_gpu, tex.width, tex.height);
        ffi::dkMemBlockDestroy(staging);
        copy_result
    }
}

unsafe fn upload_texture_sync(
    device: ffi::DkDevice,
    queue: ffi::DkQueue,
    tex: &GpuImage,
    staging_gpu: ffi::DkGpuAddr,
    width: u32,
    height: u32,
) -> Result<(), String> {
    // SAFETY: device and queue are live handles; cmd, cmd_mem, and staging_gpu stay valid until dkQueueWaitIdle
    // returns.
    unsafe {
        let cmd_mem = create_mem_block(
            device,
            CMD_MEMBLOCK_SIZE,
            ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached,
        )?;
        let cm = ffi::DkCmdBufMaker {
            device,
            userData: ptr::null_mut(),
            cbAddMem: None,
        };
        let cmd = ffi::dkCmdBufCreate(&cm);
        if cmd.is_null() {
            ffi::dkMemBlockDestroy(cmd_mem);
            return Err("cursor upload cmdbuf creation failed".into());
        }
        ffi::dkCmdBufAddMemory(cmd, cmd_mem, 0, CMD_MEMBLOCK_SIZE);
        record_copy_to_image(cmd, tex, staging_gpu, width, height);
        let list = ffi::dkCmdBufFinishList(cmd);
        if list != 0 {
            ffi::dkQueueSubmitCommands(queue, list);
        }
        ffi::dkQueueWaitIdle(queue);
        ffi::dkCmdBufDestroy(cmd);
        ffi::dkMemBlockDestroy(cmd_mem);
        Ok(())
    }
}

unsafe fn record_copy_to_image(
    cmd: ffi::DkCmdBuf,
    tex: &GpuImage,
    staging_gpu: ffi::DkGpuAddr,
    width: u32,
    height: u32,
) {
    let src = ffi::DkCopyBuf {
        addr: staging_gpu,
        rowLength: width * 4,
        imageHeight: height * width * 4,
    };
    let view = tex.view();
    let rect = ffi::DkImageRect {
        x: 0,
        y: 0,
        z: 0,
        width,
        height,
        depth: 1,
    };
    // SAFETY: staging block and command buffer hold valid staging_gpu and live tex/image views for queue-owned copy
    unsafe {
        ffi::dkCmdBufCopyBufferToImage(cmd, &src, &view, &rect, 0);
    }
}

unsafe fn load_shader(
    code_mem: ffi::DkMemBlock,
    used: &mut u32,
    bytes: &[u8],
    label: &str,
) -> Result<ffi::DkShader, String> {
    let header = parse_dksh_header(bytes).map_err(|e| format!("{label}: invalid DKSH: {e}"))?;
    let total = header.total_file_bytes();
    if total == 0 || total > 32 * 1024 * 1024 {
        return Err(format!("{label}: unreasonable DKSH size {total}"));
    }
    let offset = align_up(*used, ffi::DK_SHADER_CODE_ALIGNMENT);
    if u64::from(offset) + total + u64::from(ffi::DK_SHADER_CODE_UNUSABLE_SIZE) > u64::from(CODE_BYTES) {
        return Err(format!("{label}: exceeds {CODE_BYTES} byte shader code memblock"));
    }
    // SAFETY: code_mem is a live Code-flagged DkMemBlock; offset+total fit inside it with unusable tail
    // reserve.
    unsafe {
        let dst = ffi::dkMemBlockGetCpuAddr(code_mem).cast::<u8>();
        if dst.is_null() {
            return Err(format!("{label}: code memblock CPU address null"));
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), dst.add(offset as usize), total as usize);
    }
    let maker = ffi::DkShaderMaker {
        codeMem: code_mem,
        control: ptr::null(),
        codeOffset: offset,
        programId: 0,
    };
    let mut shader = ffi::DkShader::default();
    // SAFETY: maker references live code_mem with 256-byte-aligned codeOffset and embedded control section
    unsafe {
        ffi::dkShaderInitialize(&mut shader, &maker);
    }
    // SAFETY: shader was just initialized by dkShaderInitialize on a 128-byte aligned storage buffer
    if !unsafe { ffi::dkShaderIsValid(&shader) } {
        return Err(format!("{label}: dkShaderIsValid returned false"));
    }
    *used = offset + header.control_sz + header.code_sz;
    Ok(shader)
}

impl Drop for DkPresenter {
    fn drop(&mut self) {
        // SAFETY: queue is non-null and all submitted GPU work is idle-joined before destroying resources
        unsafe {
            if !self.queue.is_null() {
                ffi::dkQueueWaitIdle(self.queue);
            }
        }
        if let Some(mut sc) = self.swapchain.take() {
            sc.destroy();
        }
        for slot in &mut self.slots {
            slot.destroy();
        }
        self.slots.clear();
        self.arrow.destroy();
        self.hand.destroy();
        // SAFETY: all GPU resources, memblocks, queue, and device are non-null live handles each destroyed once
        unsafe {
            if !self.desc_mem.is_null() {
                ffi::dkMemBlockDestroy(self.desc_mem);
            }
            if !self.sampler_mem.is_null() {
                ffi::dkMemBlockDestroy(self.sampler_mem);
            }
            if !self.code_mem.is_null() {
                ffi::dkMemBlockDestroy(self.code_mem);
            }
            if !self.queue.is_null() {
                ffi::dkQueueDestroy(self.queue);
            }
            if !self.device.is_null() {
                ffi::dkDeviceDestroy(self.device);
            }
        }
    }
}
