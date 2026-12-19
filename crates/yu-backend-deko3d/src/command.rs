use core::ffi::c_void;
use core::ops::Range;
use std::boxed::Box;
use std::vec::Vec;

use wgpu_hal as hal;
use wgpu_types as wgt;

use super::Api;
use super::Buffer;
use super::DeviceResult;
use super::Resource;
use super::Texture;
use super::TextureView;
use super::ffi::*;
use super::inline::*;
use super::pipeline::BindGroup;
use super::pipeline::ComputePipeline;
use super::pipeline::FIRST_INSTANCE_SLOT;
use super::pipeline::Kind;
use super::pipeline::PUSH_CONSTANT_OFFSET;
use super::pipeline::PUSH_CONSTANT_SIZE;
use super::pipeline::PUSH_CONSTANT_SLOT;
use super::pipeline::PipelineLayout;
use super::pipeline::RenderPipeline;
use super::pipeline::Sampling;

#[derive(Clone, Copy, Debug)]
pub(crate) struct DeviceAddrs {
    pub(crate) zeros: (DkGpuAddr, u32),
    pub(crate) images: (DkGpuAddr, u32),
    pub(crate) samplers: (DkGpuAddr, u32),
    pub(crate) ubo: (DkGpuAddr, u32),
}

#[derive(Debug, Default)]
struct DrawState {
    textures: [Option<u32>; DK_NUM_TEXTURE_BINDINGS as usize],
    samplers: [Option<u32>; DK_NUM_TEXTURE_BINDINGS as usize],
    images: [Option<u32>; DK_NUM_IMAGE_BINDINGS as usize],
    textures_dirty: bool,
    sampling: Sampling,
    primitive: Option<DkPrimitive>,
    strip: bool,
    first_instance: bool,

    first_instance_written: Option<u32>,
    stencil: (u8, u8),
    stencil_ref: u8,
    index_format: Option<DkIdxFormat>,
    compute: bool,

    resolves: Vec<(DkImageView, DkImageView)>,

    bound_textures: [[Option<DkResHandle>; DK_NUM_TEXTURE_BINDINGS as usize]; STAGES],
    bound_images: [[Option<DkResHandle>; DK_NUM_IMAGE_BINDINGS as usize]; STAGES],
}

const STAGES: usize = 6;

#[derive(Debug)]
struct CommandMemory {
    device: DkDevice,
    blocks: Vec<(DkMemBlock, u32)>,
}

unsafe extern "C" fn add_memory(user: *mut c_void, cmdbuf: DkCmdBuf, min_size: usize) {
    let memory = unsafe { &mut *user.cast::<CommandMemory>() };
    let size =
        super::align_up(min_size as u64, DK_MEMBLOCK_ALIGNMENT as u64).max(super::COMMAND_MEMORY_SIZE as u64) as u32;

    let Some(b) = (unsafe {
        super::mem_block(
            memory.device,
            size,
            DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached,
        )
    }) else {
        return;
    };
    memory.blocks.push((b, size));
    unsafe { dkCmdBufAddMemory(cmdbuf, b, 0, size) };
}

#[derive(Debug)]
pub struct CommandEncoder {
    cmdbuf: DkCmdBuf,

    memory: Box<CommandMemory>,
    addrs: DeviceAddrs,
    empty: bool,

    lists: Vec<(DkCmdList, u32)>,
    commands: u32,
    entries: u32,

    barrier_pending: bool,
    state: DrawState,
}

unsafe impl Send for CommandEncoder {}
unsafe impl Sync for CommandEncoder {}

#[derive(Debug)]
pub struct CommandBuffer {
    pub(crate) lists: Vec<(DkCmdList, u32)>,
}

const LIST_ENTRIES: u32 = 4;

const LIST_COMMANDS: u32 = 256;

impl CommandEncoder {
    pub(crate) unsafe fn new(device: DkDevice, addrs: DeviceAddrs) -> DeviceResult<Self> {
        let mut memory = Box::new(CommandMemory {
            device,
            blocks: Vec::new(),
        });
        let mut maker = unsafe { core::mem::zeroed::<DkCmdBufMaker>() };
        unsafe { dkCmdBufMakerDefaults(&mut maker, device) };
        maker.userData = core::ptr::from_mut(&mut *memory).cast();
        maker.cbAddMem = Some(add_memory);
        let cmdbuf = unsafe { dkCmdBufCreate(&maker) };
        if cmdbuf.is_null() {
            return Err(hal::DeviceError::OutOfMemory);
        }
        Ok(Self {
            cmdbuf,
            memory,
            addrs,
            empty: true,
            lists: Vec::new(),
            commands: 0,
            entries: 0,
            barrier_pending: false,
            state: DrawState::default(),
        })
    }

    fn cmd(&mut self) -> DkCmdBuf {
        let c = self.cmdbuf;
        if self.commands >= LIST_COMMANDS {
            self.finish_list();
        }
        self.commands += 1;
        if self.empty {
            self.empty = false;
            let f = self.addrs;
            unsafe {
                dkCmdBufBindImageDescriptorSet(c, f.images.0, f.images.1);
                dkCmdBufBindSamplerDescriptorSet(c, f.samplers.0, f.samplers.1);

                dkCmdBufBarrier(c, DkBarrier::DkBarrier_None, DkInvalidateFlags_Descriptors);
            }
        }
        if self.barrier_pending {
            self.barrier_pending = false;

            self.entries += 1;
            unsafe {
                dkCmdBufBarrier(
                    c,
                    DkBarrier::DkBarrier_Full,
                    DkInvalidateFlags_Image | DkInvalidateFlags_Shader,
                )
            };
        }
        c
    }

    fn finish_list(&mut self) {
        let list = unsafe { dkCmdBufFinishList(self.cmdbuf) };
        if list != 0 {
            self.lists.push((list, self.entries + LIST_ENTRIES));
        }
        self.commands = 0;
        self.entries = 0;
    }

    fn stages(&self) -> &'static [DkStage] {
        if self.state.compute {
            &[DkStage::DkStage_Compute]
        } else {
            &[DkStage::DkStage_Vertex, DkStage::DkStage_Fragment]
        }
    }

    fn bind_textures(&mut self) {
        if !self.state.textures_dirty {
            return;
        }
        self.state.textures_dirty = false;
        let c = self.cmd();
        let stages = self.stages();
        let e = &mut self.state;
        for &stage in stages {
            let s = stage as usize;
            for &(unit, t, m) in &e.sampling.textures {
                let image = e.textures.get(t as usize).copied().flatten().unwrap_or(0);
                let sampler = m
                    .and_then(|m| e.samplers.get(m as usize).copied().flatten())
                    .unwrap_or(0);
                let h = unsafe { dkMakeTextureHandle(image, sampler) };
                let Some(bound) = e.bound_textures[s].get_mut(unit as usize) else {
                    continue;
                };
                if *bound != Some(h) {
                    *bound = Some(h);
                    unsafe { dkCmdBufBindTextures(c, stage, unit as u32, &h, 1) };
                }
            }
            for &i in &e.sampling.images {
                let h = unsafe { dkMakeImageHandle(e.images.get(i as usize).copied().flatten().unwrap_or(0)) };
                let Some(bound) = e.bound_images[s].get_mut(i as usize) else {
                    continue;
                };
                if *bound != Some(h) {
                    *bound = Some(h);
                    unsafe { dkCmdBufBindImages(c, stage, i as u32, &h, 1) };
                }
            }
        }
    }

    fn write_first_instance(&mut self, first: u32) {
        if !self.state.first_instance || self.state.first_instance_written == Some(first) {
            return;
        }
        self.state.first_instance_written = Some(first);
        let (ubo, size) = self.addrs.ubo;
        let c = self.cmd();
        unsafe { dkCmdBufPushConstants(c, ubo, size, 0, 4, core::ptr::from_ref(&first).cast()) };
    }

    fn bind_push_constants(&mut self) {
        let c = self.cmd();
        let gpu = self.addrs.ubo.0 + PUSH_CONSTANT_OFFSET;
        for &stage in self.stages() {
            unsafe { dkCmdBufBindUniformBuffer(c, stage, PUSH_CONSTANT_SLOT, gpu, PUSH_CONSTANT_SIZE) };
        }
    }

    fn barrier(&mut self) {
        self.barrier_pending = true;
    }
}

fn buffer_needs_barrier(t: &hal::StateTransition<wgt::BufferUses>) -> bool {
    use wgt::BufferUses as U;
    let gpu_from = t.from - (U::MAP_READ | U::MAP_WRITE);
    !gpu_from.is_empty() && (gpu_from.intersects(U::EXCLUSIVE) || t.to.intersects(U::EXCLUSIVE))
}

fn texture_needs_barrier(t: &hal::StateTransition<wgt::TextureUses>) -> bool {
    use wgt::TextureUses as U;
    let from = t.from - U::UNINITIALIZED;
    !from.is_empty() && (from.intersects(U::EXCLUSIVE) || t.to.intersects(U::EXCLUSIVE))
}

impl CommandEncoder {
    fn indirect(&mut self) {
        self.entries += 2;
    }
}

impl Drop for CommandEncoder {
    fn drop(&mut self) {
        unsafe {
            dkCmdBufDestroy(self.cmdbuf);
            for (b, _) in self.memory.blocks.drain(..) {
                dkMemBlockDestroy(b);
            }
        }
    }
}

fn subresource_view(tex: &Texture, base: &hal::TextureCopyBase, is_3d: bool) -> DkImageView {
    let mut view = unsafe { core::mem::zeroed::<DkImageView>() };
    unsafe { dkImageViewDefaults(&mut view, &*tex.image) };
    view.mipLevelOffset = base.mip_level as u8;
    view.mipLevelCount = 1;

    if !is_3d && tex.layers > 1 {
        view.layerOffset = base.array_layer as u16;
        view.layerCount = 1;
    }
    if base.aspect == hal::FormatAspects::STENCIL {
        view.dsSource = DkDsSource::DkDsSource_Stencil;
    }
    view
}

fn buffer_side(buffer: &Buffer, tex: &Texture, copy: &hal::BufferTextureCopy) -> (DkCopyBuf, u64) {
    let format = tex.format;
    let (bw, bh) = format.block_dimensions();
    let mem_block = format
        .block_copy_size(Some(copy.texture_base.aspect.map()))
        .unwrap_or(4) as u64;
    let row = copy
        .buffer_layout
        .bytes_per_row
        .map_or(copy.size.width.div_ceil(bw) as u64 * mem_block, u64::from);
    let rows = copy
        .buffer_layout
        .rows_per_image
        .map_or(copy.size.height.div_ceil(bh), |r| r.div_ceil(bh)) as u64;
    let image = row * rows;
    (
        DkCopyBuf {
            addr: buffer.gpu + copy.buffer_layout.offset,
            rowLength: row as u32,
            imageHeight: image as u32,
        },
        image,
    )
}

unsafe fn copy_buffer_texture<T>(cmd: DkCmdBuf, buffer: &Buffer, tex: &Texture, regions: T, to_texture: bool)
where
    T: Iterator<Item = hal::BufferTextureCopy>,
{
    let is_3d = tex.is_3d();
    for copy in regions {
        let (mut side, per_image) = buffer_side(buffer, tex, &copy);
        let o = copy.texture_base.origin;
        let layers = if is_3d { 1 } else { copy.size.depth };
        for layer in 0..layers {
            let mut base = copy.texture_base.clone();
            base.array_layer += layer;
            let view = subresource_view(tex, &base, is_3d);
            let rect = DkImageRect {
                x: o.x,
                y: o.y,
                z: if is_3d { o.z } else { 0 },
                width: copy.size.width,
                height: copy.size.height,
                depth: if is_3d { copy.size.depth } else { 1 },
            };
            unsafe {
                if to_texture {
                    dkCmdBufCopyBufferToImage(cmd, &side, &view, &rect, 0);
                } else {
                    dkCmdBufCopyImageToBuffer(cmd, &view, &rect, &side, 0);
                }
            }
            side.addr += per_image;
        }
    }
}

mod encoder;
