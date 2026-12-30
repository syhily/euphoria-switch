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
    shared: std::sync::Weak<Shared>,
    pub(crate) addrs: DeviceAddrs,
    pub(crate) state: DrawState,
    pub(crate) pending_barrier: Option<(ffi::DkBarrier, u32)>,
    color_views: Vec<Option<ffi::DkImageView>>,
    color_targets: Vec<*const ffi::DkImageView>,
    handles: Vec<ffi::DkResHandle>,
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
            owner: Some(Recording::acquire(shared.clone())?),
            shared: std::sync::Arc::downgrade(&shared),
            addrs,
            state: DrawState::default(),
            pending_barrier: None,
            color_views: Vec::new(),
            color_targets: Vec::new(),
            handles: Vec::with_capacity(8),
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

    pub(crate) fn ensure_owner(&mut self) {
        if self.owner.is_some() {
            return;
        }
        let Some(shared) = self.shared.upgrade() else {
            command_failure("deko3d: shared device dropped during command encoding");
        };
        match Recording::acquire(shared) {
            Ok(recording) => self.owner = Some(recording),
            Err(_) => command_failure("deko3d: command buffer allocation failed"),
        }
    }

    pub(crate) fn cmd(&mut self) -> DkCmdBuf {
        self.ensure_owner();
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
        if let Some((mode, invalidate)) = self.pending_barrier.take() {
            // SAFETY: c is the active command handle and barrier flags were merged by hazard kind.
            unsafe { ffi::dkCmdBufBarrier(c, mode, invalidate) };
        }
        c
    }

    pub(crate) fn finish(&mut self) -> Arc<Recording> {
        let mut old = self.owner.take().expect("active recording");
        // SAFETY: Sign off the active control list before transferring its Recording to the queue or dropping it.
        old.list = unsafe { ffi::dkCmdBufFinishList(old.cmd) };
        self.state = DrawState::default();
        self.pending_barrier = None;
        Arc::new(*old)
    }

    pub(crate) fn reset_recording(&mut self) {
        if let Some(rec) = self.owner.as_deref_mut() {
            // SAFETY: cmd belongs to an unsubmitted Recording, so resetting its cursors is GPU-safe.
            unsafe { ffi::dkCmdBufClear(rec.cmd) };
            rec.list = 0;
            rec.entries = 0;
            rec.has_commands = false;
        }
        self.state = DrawState::default();
        self.pending_barrier = None;
    }

    pub(crate) fn barrier(&mut self) {
        self.barrier_with(ffi::DkBarrier::DkBarrier_Fragments, ffi::DkInvalidateFlags_Image);
    }

    pub(crate) fn compute_done(&mut self) {
        // External constraint: DkBarrier_Primitives completes every prior compute job and primitive
        // without disabling command list prefetch like DkBarrier_Full does.
        self.barrier_with(
            ffi::DkBarrier::DkBarrier_Primitives,
            ffi::DkInvalidateFlags_Image | ffi::DkInvalidateFlags_Shader,
        );
    }

    pub(crate) fn barrier_with(&mut self, mode: ffi::DkBarrier, invalidate: u32) {
        match self.pending_barrier.as_mut() {
            Some((pending_mode, pending_flags)) => {
                *pending_flags |= invalidate;
                if barrier_rank(mode) > barrier_rank(*pending_mode) {
                    *pending_mode = mode;
                }
            }
            None => self.pending_barrier = Some((mode, invalidate)),
        }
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
        if self.state.sampling.textures.is_empty() && self.state.sampling.images.is_empty() {
            return;
        }
        let c = self.cmd();
        let textures = self.state.textures;
        let samplers = self.state.samplers;
        let images = self.state.images;
        self.handles.clear();
        for &stage in self.stages() {
            let mut run_unit: Option<u32> = None;
            for &(unit, t, m) in &self.state.sampling.textures {
                let unit_u32 = u32::from(unit);
                if run_unit.is_some_and(|first| first + self.handles.len() as u32 != unit_u32) {
                    if let Some(first) = run_unit {
                        // SAFETY: handles are contiguous starting at first and valid for this stage.
                        unsafe {
                            dkCmdBufBindTextures(c, stage, first, self.handles.as_ptr(), self.handles.len() as u32)
                        };
                    }
                    self.handles.clear();
                    run_unit = None;
                }
                if run_unit.is_none() {
                    run_unit = Some(unit_u32);
                }
                let image = textures.get(usize::from(t)).copied().flatten().unwrap_or(0);
                let sampler = m
                    .and_then(|m| samplers.get(usize::from(m)).copied().flatten())
                    .unwrap_or(0);
                self.handles.push(make_texture_handle(image, sampler));
            }
            if let Some(first) = run_unit {
                // SAFETY: trailing contiguous texture handle run for this stage.
                unsafe { dkCmdBufBindTextures(c, stage, first, self.handles.as_ptr(), self.handles.len() as u32) };
            }

            self.handles.clear();
            let mut image_run: Option<u32> = None;
            for &i in &self.state.sampling.images {
                let unit_u32 = u32::from(i);
                if image_run.is_some_and(|first| first + self.handles.len() as u32 != unit_u32) {
                    if let Some(first) = image_run {
                        // SAFETY: contiguous image handle run for this stage.
                        unsafe {
                            dkCmdBufBindImages(c, stage, first, self.handles.as_ptr(), self.handles.len() as u32)
                        };
                    }
                    self.handles.clear();
                    image_run = None;
                }
                if image_run.is_none() {
                    image_run = Some(unit_u32);
                }
                let descriptor = images.get(usize::from(i)).copied().flatten().unwrap_or(0);
                self.handles.push(make_image_handle(descriptor));
            }
            if let Some(first) = image_run {
                // SAFETY: trailing contiguous image handle run for this stage.
                unsafe { dkCmdBufBindImages(c, stage, first, self.handles.as_ptr(), self.handles.len() as u32) };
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

fn barrier_rank(mode: ffi::DkBarrier) -> u8 {
    match mode {
        ffi::DkBarrier::DkBarrier_Full => 4,
        ffi::DkBarrier::DkBarrier_Primitives => 3,
        ffi::DkBarrier::DkBarrier_Tiles | ffi::DkBarrier::DkBarrier_Fragments => 2,
        _ => 0,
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
