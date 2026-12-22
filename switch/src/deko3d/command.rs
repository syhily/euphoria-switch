mod copy;
mod encoder;

use core::ffi::c_void;
use std::boxed::Box;
use std::vec::Vec;

use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::DeviceResult;
use crate::deko3d::ffi;
use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DK_NUM_IMAGE_BINDINGS;
use crate::deko3d::ffi::DK_NUM_TEXTURE_BINDINGS;
use crate::deko3d::ffi::DkBarrier;
use crate::deko3d::ffi::DkBufExtents;
use crate::deko3d::ffi::DkCmdBuf;
use crate::deko3d::ffi::DkCmdBufMaker;
use crate::deko3d::ffi::DkCmdList;
use crate::deko3d::ffi::DkDevice;
use crate::deko3d::ffi::DkGpuAddr;
use crate::deko3d::ffi::DkIdxFormat;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkInvalidateFlags_Descriptors;
use crate::deko3d::ffi::DkInvalidateFlags_Image;
use crate::deko3d::ffi::DkInvalidateFlags_Shader;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkPrimitive;
use crate::deko3d::ffi::DkResHandle;
use crate::deko3d::ffi::DkStage;
use crate::deko3d::ffi::dkCmdBufAddMemory;
use crate::deko3d::ffi::dkCmdBufBarrier;
use crate::deko3d::ffi::dkCmdBufBindImageDescriptorSet;
use crate::deko3d::ffi::dkCmdBufBindImages;
use crate::deko3d::ffi::dkCmdBufBindSamplerDescriptorSet;
use crate::deko3d::ffi::dkCmdBufBindTextures;
use crate::deko3d::ffi::dkCmdBufBindUniformBuffers;
use crate::deko3d::ffi::dkCmdBufCreate;
use crate::deko3d::ffi::dkCmdBufDestroy;
use crate::deko3d::ffi::dkCmdBufFinishList;
use crate::deko3d::ffi::dkCmdBufPushConstants;
use crate::deko3d::ffi::dkMemBlockDestroy;
use crate::deko3d::ffi::make_image_handle;
use crate::deko3d::ffi::make_texture_handle;
use crate::deko3d::pipeline::PUSH_CONSTANT_OFFSET;
use crate::deko3d::pipeline::PUSH_CONSTANT_SIZE;
use crate::deko3d::pipeline::PUSH_CONSTANT_SLOT;
use crate::deko3d::pipeline::Sampling;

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
    let size = crate::deko3d::align_up(min_size as u64, DK_MEMBLOCK_ALIGNMENT as u64)
        .max(crate::deko3d::COMMAND_MEMORY_SIZE as u64) as u32;

    let Some(b) = (unsafe {
        crate::deko3d::mem_block(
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
pub(crate) struct DummyTarget {
    pub(crate) _image: Box<ffi::DkImage>,
    pub(crate) memory: DkMemBlock,
    pub(crate) width: u32,
    pub(crate) height: u32,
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
    pub(crate) dummy_rt: Vec<DummyTarget>,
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
        let mut maker = DkCmdBufMaker::defaults(device);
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
            dummy_rt: Vec::new(),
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
            self.lists.push((
                list,
                self.commands.saturating_add(self.entries).saturating_add(LIST_ENTRIES),
            ));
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
                let h = make_texture_handle(image, sampler);
                let Some(bound) = e.bound_textures[s].get_mut(unit as usize) else {
                    continue;
                };
                if *bound != Some(h) {
                    *bound = Some(h);
                    unsafe { dkCmdBufBindTextures(c, stage, unit as u32, &h, 1) };
                }
            }
            for &i in &e.sampling.images {
                let h = make_image_handle(e.images.get(i as usize).copied().flatten().unwrap_or(0));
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
        // SAFETY: c is a live command buffer handle and first points to 4 readable bytes on the stack.
        unsafe { dkCmdBufPushConstants(c, ubo, size, 0, 4, core::ptr::from_ref(&first).cast()) };
    }

    fn bind_push_constants(&mut self) {
        let c = self.cmd();
        let gpu = self.addrs.ubo.0 + PUSH_CONSTANT_OFFSET;
        let extents = DkBufExtents {
            addr: gpu,
            size: PUSH_CONSTANT_SIZE,
        };
        for &stage in self.stages() {
            // SAFETY: c is a live command buffer handle and extents points to a valid DkBufExtents.
            unsafe { dkCmdBufBindUniformBuffers(c, stage, PUSH_CONSTANT_SLOT, &extents, 1) };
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
            for dummy in self.dummy_rt.drain(..) {
                dkMemBlockDestroy(dummy.memory);
            }
        }
    }
}
