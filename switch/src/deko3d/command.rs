mod copy;
mod encoder;

use std::sync::Arc;
use std::vec::Vec;

use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::ffi;
use crate::deko3d::ffi::DkBufExtents;
use crate::deko3d::ffi::DkCmdBuf;
use crate::deko3d::ffi::DkGpuAddr;
use crate::deko3d::ffi::DkStage;
use crate::deko3d::ffi::dkCmdBufBindImages;
use crate::deko3d::ffi::dkCmdBufBindTextures;
use crate::deko3d::ffi::dkCmdBufBindUniformBuffers;
use crate::deko3d::ffi::dkCmdBufPushConstants;
use crate::deko3d::ffi::make_image_handle;
use crate::deko3d::ffi::make_texture_handle;
use crate::deko3d::pipeline::PUSH_CONSTANT_OFFSET;
use crate::deko3d::pipeline::PUSH_CONSTANT_SIZE;
use crate::deko3d::pipeline::PUSH_CONSTANT_SLOT;
use crate::deko3d::pipeline::Sampling;
use crate::deko3d::recording::Recording;
use crate::deko3d::shared::Shared;

#[derive(Clone, Copy, Debug)]
pub(crate) struct DeviceAddrs {
    pub zeros: (DkGpuAddr, u32),
    pub images: (DkGpuAddr, u32),
    pub samplers: (DkGpuAddr, u32),
    pub ubo: (DkGpuAddr, u32),
}

#[derive(Debug, Default)]
pub(crate) struct DrawState {
    pub textures: [Option<u32>; 32],
    pub samplers: [Option<u32>; 32],
    pub images: [Option<u32>; 8],
    pub textures_dirty: bool,
    pub sampling: Sampling,
    pub primitive: Option<ffi::DkPrimitive>,
    pub strip: bool,
    pub first_instance: bool,
    pub first_instance_written: Option<u32>,
    pub stencil: (u8, u8),
    pub stencil_ref: u8,
    pub index_format: Option<ffi::DkIdxFormat>,
    pub compute: bool,
    pub resolves: Vec<(ffi::DkImageView, ffi::DkImageView)>,
}

pub struct CommandEncoder {
    owner: Option<Box<Recording>>,
    pub(crate) addrs: DeviceAddrs,
    pub(crate) state: DrawState,
    pub(crate) barrier_pending: bool,
}

// SAFETY: Box<Recording> keeps its allocation address fixed while deko3d owns userData.
unsafe impl Send for CommandEncoder {}
// SAFETY: wgpu-hal only mutates an encoder through exclusive borrows.
unsafe impl Sync for CommandEncoder {}

impl std::fmt::Debug for CommandEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandEncoder").finish_non_exhaustive()
    }
}

impl CommandEncoder {
    pub(crate) fn new(shared: Arc<Shared>, addrs: DeviceAddrs) -> Result<Self, hal::DeviceError> {
        Ok(Self {
            owner: Some(Recording::new(shared)?),
            addrs,
            state: DrawState::default(),
            barrier_pending: false,
        })
    }

    pub(crate) fn owner_shared(&self) -> Arc<Shared> {
        self.recording().shared.upgrade().expect("device alive")
    }

    pub(crate) fn recording(&self) -> &Recording {
        self.owner.as_deref().expect("active recording")
    }
    pub(crate) fn recording_mut(&mut self) -> &mut Recording {
        self.owner.as_deref_mut().expect("active recording")
    }

    pub(crate) fn cmd(&mut self) -> DkCmdBuf {
        let c = self.recording().cmd;
        let first = !self.recording().has_commands;
        {
            let r = self.recording_mut();
            r.has_commands = true;
            r.entries += 1;
        }
        if first {
            // SAFETY: Descriptor blocks belong to the same live device and the command handle is recording.
            unsafe {
                ffi::dkCmdBufBindImageDescriptorSet(c, self.addrs.images.0, self.addrs.images.1);
                ffi::dkCmdBufBindSamplerDescriptorSet(c, self.addrs.samplers.0, self.addrs.samplers.1);
                ffi::dkCmdBufBarrier(c, ffi::DkBarrier::DkBarrier_None, ffi::DkInvalidateFlags_Descriptors);
            }
        }
        if self.barrier_pending {
            self.barrier_pending = false;
            // SAFETY: c is the active command handle and barriers use deko3d's full-cache invalidation contract.
            unsafe {
                ffi::dkCmdBufBarrier(
                    c,
                    ffi::DkBarrier::DkBarrier_Full,
                    ffi::DkInvalidateFlags_Image | ffi::DkInvalidateFlags_Shader | ffi::DkInvalidateFlags_L2Cache,
                )
            };
        }
        c
    }

    pub(crate) fn finish(&mut self) -> Arc<Recording> {
        let shared = self.owner_shared();
        let mut old = self.owner.take().expect("active recording");
        // SAFETY: Sign off the active control list before transferring its Recording to the queue or dropping it.
        old.list = unsafe { ffi::dkCmdBufFinishList(old.cmd) };
        self.owner = Recording::new(shared).ok();
        if self.owner.is_none() {
            command_failure("deko3d: command buffer allocation failed");
        }
        self.state = DrawState::default();
        self.barrier_pending = false;
        Arc::new(*old)
    }

    pub(crate) fn barrier(&mut self) {
        self.barrier_pending = true;
    }
    pub(crate) fn stages(&self) -> &'static [DkStage] {
        if self.state.compute {
            &[DkStage::DkStage_Compute]
        } else {
            &[DkStage::DkStage_Vertex, DkStage::DkStage_Fragment]
        }
    }

    pub(crate) fn bind_textures(&mut self) {
        if !self.state.textures_dirty {
            return;
        }
        self.state.textures_dirty = false;
        let c = self.cmd();
        let textures = self.state.textures;
        let samplers = self.state.samplers;
        let images = self.state.images;
        let mut sampling = self.state.sampling.clone();
        sampling.textures.sort_unstable();
        sampling.images.sort_unstable();
        for &stage in self.stages() {
            for &(unit, t, m) in &sampling.textures {
                let image = textures.get(t as usize).copied().flatten().unwrap_or(0);
                let sampler = m.and_then(|m| samplers.get(m as usize).copied().flatten()).unwrap_or(0);
                let handle = make_texture_handle(image, sampler);
                // SAFETY: unit is below 32 and handle encodes one live texture descriptor pair.
                unsafe { dkCmdBufBindTextures(c, stage, unit as u32, &handle, 1) };
            }
            for &i in &sampling.images {
                let handle = make_image_handle(images.get(i as usize).copied().flatten().unwrap_or(0));
                // SAFETY: i is below 8 and handle encodes one live image descriptor.
                unsafe { dkCmdBufBindImages(c, stage, i as u32, &handle, 1) };
            }
        }
    }

    pub(crate) fn write_first_instance(&mut self, first: u32) {
        if !self.state.first_instance || self.state.first_instance_written == Some(first) {
            return;
        }
        self.state.first_instance_written = Some(first);
        let c = self.cmd();
        // SAFETY: The retained UBO is aligned and the stack value lives through the call.
        unsafe { dkCmdBufPushConstants(c, self.addrs.ubo.0, self.addrs.ubo.1, 0, 4, (&raw const first).cast()) };
    }

    pub(crate) fn bind_push_constants(&mut self) {
        let c = self.cmd();
        let extents = DkBufExtents {
            addr: self.addrs.ubo.0 + PUSH_CONSTANT_OFFSET,
            size: PUSH_CONSTANT_SIZE,
        };
        for &stage in self.stages() {
            // SAFETY: The reserved UBO range backs immediate constants for every bound stage.
            unsafe { dkCmdBufBindUniformBuffers(c, stage, PUSH_CONSTANT_SLOT, &extents, 1) };
        }
    }
}

fn command_failure(message: &str) -> ! {
    #[cfg(not(target_os = "horizon"))]
    let _ = message;
    #[cfg(target_os = "horizon")]
    {
        crate::report_error(message);
        crate::horizon::immediate_exit();
    }
    #[cfg(not(target_os = "horizon"))]
    std::process::abort();
}

pub(crate) fn buffer_needs_barrier(t: &hal::StateTransition<wgt::BufferUses>) -> bool {
    use wgt::BufferUses as U;

    let from = t.from - (U::MAP_READ | U::MAP_WRITE);
    !from.is_empty() && (from.intersects(U::EXCLUSIVE) || t.to.intersects(U::EXCLUSIVE))
}

pub(crate) fn texture_needs_barrier(t: &hal::StateTransition<wgt::TextureUses>) -> bool {
    use wgt::TextureUses as U;

    let from = t.from - U::UNINITIALIZED;
    let writes = U::EXCLUSIVE | U::DEPTH_WRITE | U::STENCIL_WRITE;
    !from.is_empty() && (from.intersects(writes) || t.to.intersects(writes))
}
