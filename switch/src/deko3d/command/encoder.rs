use core::ops::Range;
use std::vec::Vec;

use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::Api;
use crate::deko3d::Buffer;
use crate::deko3d::DeviceResult;
use crate::deko3d::DkColorMask_RGBA;
use crate::deko3d::DkColorWriteState;
use crate::deko3d::DkDepthStencilState;
use crate::deko3d::DkFace;
use crate::deko3d::DkImageRect;
use crate::deko3d::DkScissor;
use crate::deko3d::DkShader;
use crate::deko3d::DkStageFlag_Compute;
use crate::deko3d::DkStageFlag_GraphicsMask;
use crate::deko3d::DkViewport;
use crate::deko3d::Resource;
use crate::deko3d::Texture;
use crate::deko3d::TextureView;
use crate::deko3d::align_up;
use crate::deko3d::command::CommandBuffer;
use crate::deko3d::command::CommandEncoder;
use crate::deko3d::command::DrawState;
use crate::deko3d::command::buffer_needs_barrier;
use crate::deko3d::command::copy::copy_buffer_texture;
use crate::deko3d::command::copy::subresource_view;
use crate::deko3d::command::texture_needs_barrier;
use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkBarrier;
use crate::deko3d::ffi::DkBufExtents;
use crate::deko3d::ffi::DkIdxFormat;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkInvalidateFlags_Image;
use crate::deko3d::ffi::DkStage;
use crate::deko3d::ffi::dkCmdBufAddMemory;
use crate::deko3d::ffi::dkCmdBufBarrier;
use crate::deko3d::ffi::dkCmdBufBindBlendStates;
use crate::deko3d::ffi::dkCmdBufBindColorState;
use crate::deko3d::ffi::dkCmdBufBindColorWriteState;
use crate::deko3d::ffi::dkCmdBufBindDepthStencilState;
use crate::deko3d::ffi::dkCmdBufBindIdxBuffer;
use crate::deko3d::ffi::dkCmdBufBindMultisampleState;
use crate::deko3d::ffi::dkCmdBufBindRasterizerState;
use crate::deko3d::ffi::dkCmdBufBindRenderTargets;
use crate::deko3d::ffi::dkCmdBufBindShaders;
use crate::deko3d::ffi::dkCmdBufBindStorageBuffers;
use crate::deko3d::ffi::dkCmdBufBindUniformBuffers;
use crate::deko3d::ffi::dkCmdBufBindVtxAttribState;
use crate::deko3d::ffi::dkCmdBufBindVtxBufferState;
use crate::deko3d::ffi::dkCmdBufBindVtxBuffers;
use crate::deko3d::ffi::dkCmdBufClear;
use crate::deko3d::ffi::dkCmdBufClearColor;
use crate::deko3d::ffi::dkCmdBufClearDepthStencil;
use crate::deko3d::ffi::dkCmdBufCopyBuffer;
use crate::deko3d::ffi::dkCmdBufCopyImage;
use crate::deko3d::ffi::dkCmdBufDispatchCompute;
use crate::deko3d::ffi::dkCmdBufDispatchComputeIndirect;
use crate::deko3d::ffi::dkCmdBufDraw;
use crate::deko3d::ffi::dkCmdBufDrawIndexed;
use crate::deko3d::ffi::dkCmdBufDrawIndexedIndirect;
use crate::deko3d::ffi::dkCmdBufDrawIndirect;
use crate::deko3d::ffi::dkCmdBufFinishList;
use crate::deko3d::ffi::dkCmdBufPushConstants;
use crate::deko3d::ffi::dkCmdBufResolveImage;
use crate::deko3d::ffi::dkCmdBufSetBlendConst;
use crate::deko3d::ffi::dkCmdBufSetDepthBias;
use crate::deko3d::ffi::dkCmdBufSetPrimitiveRestart;
use crate::deko3d::ffi::dkCmdBufSetSampleMask;
use crate::deko3d::ffi::dkCmdBufSetScissors;
use crate::deko3d::ffi::dkCmdBufSetStencil;
use crate::deko3d::ffi::dkCmdBufSetViewports;
use crate::deko3d::ffi::dkMemBlockDestroy;
use crate::deko3d::pipeline::BindGroup;
use crate::deko3d::pipeline::ComputePipeline;
use crate::deko3d::pipeline::FIRST_INSTANCE_SLOT;
use crate::deko3d::pipeline::Kind;
use crate::deko3d::pipeline::PUSH_CONSTANT_OFFSET;
use crate::deko3d::pipeline::PUSH_CONSTANT_SIZE;
use crate::deko3d::pipeline::PipelineLayout;
use crate::deko3d::pipeline::RenderPipeline;

impl CommandEncoder {
    fn dummy_target_view(&mut self, width: u32, height: u32) -> DeviceResult<DkImageView> {
        if let Some(dummy) = self.dummy_rt.iter().find(|d| d.width >= width && d.height >= height) {
            return Ok(DkImageView::defaults(&*dummy._image));
        }
        use crate::deko3d::ffi::DkImageFlags_UsageRender;
        use crate::deko3d::ffi::DkImageFormat;
        use crate::deko3d::ffi::DkImageLayout;
        use crate::deko3d::ffi::DkImageLayoutMaker;
        use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
        use crate::deko3d::ffi::DkMemBlockFlags_Image;
        use crate::deko3d::ffi::dkImageInitialize;
        use crate::deko3d::ffi::dkImageLayoutGetAlignment;
        use crate::deko3d::ffi::dkImageLayoutGetSize;
        use crate::deko3d::ffi::dkImageLayoutInitialize;
        use crate::deko3d::mem_block;

        let device = self.memory.device;
        let mut maker = DkImageLayoutMaker::defaults(device);
        maker.format = DkImageFormat::DkImageFormat_RGBA8_Unorm;
        maker.flags = DkImageFlags_UsageRender;
        maker.dimensions = [width.max(64), height.max(64), 1];
        let mut layout = DkImageLayout::default();
        // SAFETY: layout is writable storage and maker is a valid layout maker.
        unsafe { dkImageLayoutInitialize(&mut layout, &maker) };
        // SAFETY: layout was initialized above.
        let alignment = (unsafe { dkImageLayoutGetAlignment(&layout) } as u64).max(DK_MEMBLOCK_ALIGNMENT as u64);
        // SAFETY: layout was initialized above.
        let raw_size = unsafe { dkImageLayoutGetSize(&layout) };
        let size = u32::try_from(align_up(raw_size, alignment)).map_err(|_| hal::DeviceError::OutOfMemory)?;
        // SAFETY: device is a live deko3d device handle.
        let memory = unsafe { mem_block(device, size, DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image) }
            .ok_or(hal::DeviceError::OutOfMemory)?;
        let mut image = Box::new(crate::deko3d::ffi::DkImage::default());
        // SAFETY: image is heap-allocated writable storage and layout/memory are live and sized to fit.
        unsafe { dkImageInitialize(&mut *image, &layout, memory, 0) };
        let view = DkImageView::defaults(&*image);
        self.dummy_rt.push(crate::deko3d::command::DummyTarget {
            _image: image,
            memory,
            width: width.max(64),
            height: height.max(64),
        });
        Ok(view)
    }
}

// External constraint: wgpu-hal trait signatures include parameters that deko3d does not consume.
#[allow(unused_variables)]
impl hal::CommandEncoder for CommandEncoder {
    type A = Api;

    unsafe fn begin_encoding(&mut self, label: hal::Label) -> DeviceResult<()> {
        self.empty = true;
        self.lists.clear();
        self.commands = 0;
        self.entries = 0;
        self.barrier_pending = false;
        self.state = DrawState::default();
        Ok(())
    }
    unsafe fn discard_encoding(&mut self) {
        unsafe { dkCmdBufFinishList(self.cmdbuf) };
        self.lists.clear();
        self.commands = 0;
        self.entries = 0;
        self.barrier_pending = false;
        self.empty = true;
        self.state = DrawState::default();
    }
    unsafe fn end_encoding(&mut self) -> DeviceResult<CommandBuffer> {
        if self.barrier_pending {
            self.cmd();
        }
        if !self.empty {
            self.finish_list();
        }
        self.commands = 0;
        self.entries = 0;
        Ok(CommandBuffer {
            lists: core::mem::take(&mut self.lists),
        })
    }
    unsafe fn reset_all<I>(&mut self, command_buffers: I) {
        unsafe { dkCmdBufClear(self.cmdbuf) };
        let mut blocks = core::mem::take(&mut self.memory.blocks).into_iter();
        if let Some((b, size)) = blocks.next() {
            for (rest, _) in blocks {
                unsafe { dkMemBlockDestroy(rest) };
            }
            unsafe { dkCmdBufAddMemory(self.cmdbuf, b, 0, size) };
            self.memory.blocks.push((b, size));
        }
    }

    unsafe fn transition_buffers<'a, T>(&mut self, barriers: T)
    where
        T: Iterator<Item = hal::BufferBarrier<'a, Buffer>>,
    {
        if barriers.into_iter().any(|b| buffer_needs_barrier(&b.usage)) {
            self.barrier();
        }
    }

    unsafe fn transition_textures<'a, T>(&mut self, barriers: T)
    where
        T: Iterator<Item = hal::TextureBarrier<'a, Texture>>,
    {
        if barriers.into_iter().any(|b| texture_needs_barrier(&b.usage)) {
            self.barrier();
        }
    }

    unsafe fn clear_buffer(&mut self, buffer: &Buffer, range: hal::MemoryRange) {
        let (zeros, size) = self.addrs.zeros;
        let c = self.cmd();
        let mut started_at = range.start;
        while started_at < range.end {
            let n = (range.end - started_at).min(size as u64);
            unsafe { dkCmdBufCopyBuffer(c, zeros, buffer.gpu + started_at, n as u32) };
            started_at += n;
        }
    }

    unsafe fn copy_buffer_to_buffer<T>(&mut self, src: &Buffer, dst: &Buffer, regions: T)
    where
        T: Iterator<Item = hal::BufferCopy>,
    {
        let c = self.cmd();
        for r in regions {
            unsafe { dkCmdBufCopyBuffer(c, src.gpu + r.src_offset, dst.gpu + r.dst_offset, r.size.get() as u32) };
        }
    }

    #[cfg(webgl)]
    unsafe fn copy_external_image_to_texture<T>(
        &mut self,
        src: &wgt::CopyExternalImageSourceInfo,
        dst: &Texture,
        dst_premultiplication: bool,
        regions: T,
    ) where
        T: Iterator<Item = hal::TextureCopy>,
    {
    }

    unsafe fn copy_texture_to_texture<T>(
        &mut self,
        src: &Texture,
        src_usage: wgt::TextureUses,
        dst: &Texture,
        regions: T,
    ) where
        T: Iterator<Item = hal::TextureCopy>,
    {
        let c = self.cmd();
        let is_3d = src.is_3d();

        let (bw, bh) = src.format.block_dimensions();
        for r in regions {
            let layers = if is_3d { 1 } else { r.size.depth };
            for layer in 0..layers {
                let (mut a, mut b) = (r.src_base.clone(), r.dst_base.clone());
                a.array_layer += layer;
                b.array_layer += layer;
                let (va, vb) = (subresource_view(src, &a, is_3d), subresource_view(dst, &b, dst.is_3d()));
                let rect = |o: wgt::Origin3d| DkImageRect {
                    x: o.x / bw,
                    y: o.y / bh,
                    z: if is_3d { o.z } else { 0 },
                    width: r.size.width.div_ceil(bw),
                    height: r.size.height.div_ceil(bh),
                    depth: if is_3d { r.size.depth } else { 1 },
                };
                let (ra, rb) = (rect(a.origin), rect(b.origin));
                unsafe { dkCmdBufCopyImage(c, &va, &ra, &vb, &rb, 0) };
            }
        }
    }

    unsafe fn copy_buffer_to_texture<T>(&mut self, src: &Buffer, dst: &Texture, regions: T)
    where
        T: Iterator<Item = hal::BufferTextureCopy>,
    {
        let c = self.cmd();
        unsafe { copy_buffer_texture(c, src, dst, regions, true) };
    }

    unsafe fn copy_texture_to_buffer<T>(&mut self, src: &Texture, src_usage: wgt::TextureUses, dst: &Buffer, regions: T)
    where
        T: Iterator<Item = hal::BufferTextureCopy>,
    {
        let c = self.cmd();
        unsafe { copy_buffer_texture(c, dst, src, regions, false) };
    }

    unsafe fn begin_query(&mut self, set: &Resource, index: u32) {}
    unsafe fn end_query(&mut self, set: &Resource, index: u32) {}
    unsafe fn write_timestamp(&mut self, set: &Resource, index: u32) {}
    unsafe fn read_acceleration_structure_compact_size(&mut self, acceleration_structure: &Resource, buf: &Buffer) {}
    unsafe fn reset_queries(&mut self, set: &Resource, range: Range<u32>) {}
    unsafe fn copy_query_results(
        &mut self,
        set: &Resource,
        range: Range<u32>,
        buffer: &Buffer,
        offset: wgt::BufferAddress,
        stride: wgt::BufferSize,
    ) {
    }

    unsafe fn begin_render_pass(
        &mut self,
        desc: &hal::RenderPassDescriptor<Resource, TextureView>,
    ) -> DeviceResult<()> {
        let dummy = if desc.color_attachments.iter().any(Option::is_none) {
            Some(self.dummy_target_view(desc.extent.width, desc.extent.height)?)
        } else {
            None
        };
        let c = self.cmd();
        let views: Vec<Option<DkImageView>> = desc
            .color_attachments
            .iter()
            .map(|a| {
                a.as_ref().map(|a| {
                    let mut v = a.target.view.view;
                    if let Some(slice) = a.depth_slice {
                        v.layerOffset = slice as u16;
                        v.layerCount = 1;
                    }
                    v
                })
            })
            .collect();

        let colors: Vec<*const DkImageView> = views
            .iter()
            .map(|v| match (v.as_ref(), dummy.as_ref()) {
                (Some(view), _) => core::ptr::from_ref(view),
                (None, Some(fallback)) => core::ptr::from_ref(fallback),
                (None, None) => core::ptr::null(),
            })
            .collect();
        self.state.resolves = desc
            .color_attachments
            .iter()
            .flatten()
            .filter_map(|a| Some((a.target.view.view, a.resolve_target.as_ref()?.view.view)))
            .collect();
        let depth = desc.depth_stencil_attachment.as_ref().map(|d| d.target.view.view);
        unsafe {
            dkCmdBufBindRenderTargets(
                c,
                colors.as_ptr(),
                colors.len() as u32,
                depth.as_ref().map_or(core::ptr::null(), core::ptr::from_ref),
            );
            let (w, h) = (desc.extent.width, desc.extent.height);
            dkCmdBufSetViewports(
                c,
                0,
                &DkViewport {
                    x: 0.0,
                    y: 0.0,
                    width: w as f32,
                    height: h as f32,
                    near: 0.0,
                    far: 1.0,
                },
                1,
            );
            dkCmdBufSetScissors(
                c,
                0,
                &DkScissor {
                    x: 0,
                    y: 0,
                    width: w,
                    height: h,
                },
                1,
            );

            let write_all = DkColorWriteState::default();
            dkCmdBufBindColorWriteState(c, &write_all);
        }
        for (i, a) in desc.color_attachments.iter().enumerate() {
            let Some(a) = a else { continue };
            if !a.ops.contains(hal::AttachmentOps::LOAD_CLEAR) {
                continue;
            }
            let k = a.clear_value;
            let i = i as u32;
            unsafe {
                let clear_values: [u32; 4] = match a.target.view.format.sample_type(None, None) {
                    Some(wgt::TextureSampleType::Uint) => [k.r as u32, k.g as u32, k.b as u32, k.a as u32],
                    Some(wgt::TextureSampleType::Sint) => [
                        k.r as i32 as u32,
                        k.g as i32 as u32,
                        k.b as i32 as u32,
                        k.a as i32 as u32,
                    ],
                    _ => [
                        (k.r as f32).to_bits(),
                        (k.g as f32).to_bits(),
                        (k.b as f32).to_bits(),
                        (k.a as f32).to_bits(),
                    ],
                };
                // SAFETY: c is a live command buffer handle and clear_values points to 4 valid u32 values.
                dkCmdBufClearColor(c, i, DkColorMask_RGBA, clear_values.as_ptr().cast())
            }
        }
        if let Some(d) = &desc.depth_stencil_attachment {
            let clear_depth =
                d.depth_ops.contains(hal::AttachmentOps::LOAD_CLEAR) && d.target.view.format.has_depth_aspect();
            let clear_stencil =
                d.stencil_ops.contains(hal::AttachmentOps::LOAD_CLEAR) && d.target.view.format.has_stencil_aspect();
            if clear_depth || clear_stencil {
                unsafe {
                    let mut ds = DkDepthStencilState::default();
                    ds.set_depthWriteEnable(clear_depth as u32);
                    ds.set_stencilTestEnable(clear_stencil as u32);
                    dkCmdBufBindDepthStencilState(c, &ds);
                    let (z, s) = d.clear_value;
                    dkCmdBufClearDepthStencil(c, clear_depth, z, if clear_stencil { 0xff } else { 0 }, s as u8);
                }
            }
        }
        Ok(())
    }
    unsafe fn end_render_pass(&mut self) {
        let c = self.cmd();
        let resolves = core::mem::take(&mut self.state.resolves);
        if !resolves.is_empty() {
            unsafe { dkCmdBufBarrier(c, DkBarrier::DkBarrier_Fragments, DkInvalidateFlags_Image) };
        }
        for (src, dst) in resolves {
            unsafe { dkCmdBufResolveImage(c, &src, &dst) };
        }
    }

    unsafe fn set_bind_group(
        &mut self,
        layout: &PipelineLayout,
        index: u32,
        group: &BindGroup,
        dynamic_offsets: &[wgt::DynamicOffset],
    ) {
        let c = self.cmd();
        let group_layout = &layout.groups[index as usize];
        let mut offsets = dynamic_offsets.iter();
        let mut textures = false;
        for r in group.resources.iter() {
            let slot = (group_layout.slots[r.binding as usize] + r.array_index) as u32;
            let dynamic_offset = |dynamic: bool, d: &mut core::slice::Iter<'_, u32>| {
                if dynamic {
                    d.next().copied().unwrap_or(0) as u64
                } else {
                    0
                }
            };
            match r.kind {
                Kind::Uniform { gpu, size, dynamic } => {
                    let gpu = gpu + dynamic_offset(dynamic, &mut offsets);
                    for &stage in self.stages() {
                        let extents = DkBufExtents { addr: gpu, size };
                        // SAFETY: c is a live command buffer handle and extents is a valid stack DkBufExtents.
                        unsafe { dkCmdBufBindUniformBuffers(c, stage, slot, &extents, 1) };
                    }
                }
                Kind::Storage { gpu, size, dynamic } => {
                    let gpu = gpu + dynamic_offset(dynamic, &mut offsets);
                    for &stage in self.stages() {
                        let extents = DkBufExtents { addr: gpu, size };
                        // SAFETY: c is a live command buffer handle and extents is a valid stack DkBufExtents.
                        unsafe { dkCmdBufBindStorageBuffers(c, stage, slot, &extents, 1) };
                    }
                }
                Kind::SampledTexture { descriptor } => {
                    textures = true;
                    if let Some(t) = self.state.textures.get_mut(slot as usize) {
                        *t = Some(descriptor);
                    }
                }
                Kind::StorageImage { descriptor } => {
                    textures = true;
                    if let Some(t) = self.state.images.get_mut(slot as usize) {
                        *t = Some(descriptor);
                    }
                }
                Kind::BoundSampler { descriptor } => {
                    textures = true;
                    if let Some(t) = self.state.samplers.get_mut(slot as usize) {
                        *t = Some(descriptor);
                    }
                }
            }
        }

        self.state.textures_dirty |= textures;
    }
    unsafe fn set_immediates(&mut self, layout: &PipelineLayout, offset_bytes: u32, data: &[u32]) {
        let c = self.cmd();
        let gpu = self.addrs.ubo.0 + PUSH_CONSTANT_OFFSET;
        let size = (data.len() * 4) as u32;
        if offset_bytes + size <= PUSH_CONSTANT_SIZE {
            unsafe { dkCmdBufPushConstants(c, gpu, PUSH_CONSTANT_SIZE, offset_bytes, size, data.as_ptr().cast()) };
        }
    }

    unsafe fn insert_debug_marker(&mut self, label: &str) {}
    unsafe fn begin_debug_marker(&mut self, group_label: &str) {}
    unsafe fn end_debug_marker(&mut self) {}

    unsafe fn set_render_pipeline(&mut self, p: &RenderPipeline) {
        let c = self.cmd();
        let mut shaders: arrayvec::ArrayVec<*const DkShader, 2> = arrayvec::ArrayVec::new();
        shaders.push(&*p.vs.shader);
        if let Some(fs) = &p.fs {
            shaders.push(&*fs.shader);
        }
        unsafe {
            dkCmdBufBindShaders(c, DkStageFlag_GraphicsMask, shaders.as_ptr(), shaders.len() as u32);
            dkCmdBufBindRasterizerState(c, &p.rasterizer);
            dkCmdBufBindMultisampleState(c, &p.multisample);
            dkCmdBufSetSampleMask(c, p.sample_mask);
            dkCmdBufBindColorState(c, &p.color);
            dkCmdBufBindColorWriteState(c, &p.color_write);
            if !p.blends.is_empty() {
                dkCmdBufBindBlendStates(c, 0, p.blends.as_ptr(), p.blends.len() as u32);
            }
            dkCmdBufBindDepthStencilState(c, &p.depth);
            dkCmdBufSetDepthBias(c, p.depth_bias.0, p.depth_bias.1, p.depth_bias.2);
            dkCmdBufSetStencil(
                c,
                DkFace::DkFace_FrontAndBack,
                p.stencil.1,
                self.state.stencil_ref,
                p.stencil.0,
            );
            dkCmdBufBindVtxAttribState(c, p.attribs.as_ptr(), p.attribs.len() as u32);
            dkCmdBufBindVtxBufferState(c, p.vertex_buffers.as_ptr(), p.vertex_buffers.len() as u32);
            if p.first_instance {
                let extents = DkBufExtents {
                    addr: self.addrs.ubo.0,
                    size: 256,
                };
                // SAFETY: c is a live command buffer handle and extents is a valid stack DkBufExtents.
                dkCmdBufBindUniformBuffers(c, DkStage::DkStage_Vertex, FIRST_INSTANCE_SLOT, &extents, 1);
            }
        }
        if p.push_constants {
            self.bind_push_constants();
        }
        let e = &mut self.state;
        e.sampling = p.sampling.clone();
        e.primitive = Some(p.primitive);
        e.strip = p.strip;
        e.first_instance = p.first_instance;
        e.first_instance_written = None;
        e.stencil = p.stencil;
        e.textures_dirty = true;
    }

    unsafe fn set_index_buffer<'a>(
        &mut self,
        binding: hal::BufferBinding<'a, Buffer, wgt::BufferAddress>,
        format: wgt::IndexFormat,
    ) {
        let c = self.cmd();
        let f = match format {
            wgt::IndexFormat::Uint16 => DkIdxFormat::DkIdxFormat_Uint16,
            wgt::IndexFormat::Uint32 => DkIdxFormat::DkIdxFormat_Uint32,
        };
        unsafe { dkCmdBufBindIdxBuffer(c, f, binding.buffer().gpu + binding.offset) };
        self.state.index_format = Some(f);
    }
    unsafe fn set_vertex_buffer<'a>(
        &mut self,
        index: u32,
        binding: hal::BufferBinding<'a, Buffer, wgt::BufferAddress>,
    ) {
        let c = self.cmd();
        let size = if binding.size == 0 {
            binding.buffer().size - binding.offset
        } else {
            binding.size
        };
        let extents = DkBufExtents {
            addr: binding.buffer().gpu + binding.offset,
            size: size as u32,
        };
        // SAFETY: c is a live command buffer handle and extents is a valid stack DkBufExtents.
        unsafe { dkCmdBufBindVtxBuffers(c, index, &extents, 1) };
    }
    unsafe fn set_viewport(&mut self, rect: &hal::Rect<f32>, depth_range: Range<f32>) {
        let c = self.cmd();
        let v = DkViewport {
            x: rect.x,
            y: rect.y,
            width: rect.w,
            height: rect.h,
            near: depth_range.start,
            far: depth_range.end,
        };
        unsafe { dkCmdBufSetViewports(c, 0, &v, 1) };
    }
    unsafe fn set_scissor_rect(&mut self, rect: &hal::Rect<u32>) {
        let c = self.cmd();
        let s = DkScissor {
            x: rect.x,
            y: rect.y,
            width: rect.w,
            height: rect.h,
        };
        unsafe { dkCmdBufSetScissors(c, 0, &s, 1) };
    }
    unsafe fn set_stencil_reference(&mut self, value: u32) {
        let c = self.cmd();
        self.state.stencil_ref = value as u8;
        let (readback, color_write) = self.state.stencil;
        unsafe { dkCmdBufSetStencil(c, DkFace::DkFace_FrontAndBack, color_write, value as u8, readback) };
    }
    unsafe fn set_blend_constants(&mut self, color: &[f32; 4]) {
        let c = self.cmd();
        unsafe { dkCmdBufSetBlendConst(c, color[0], color[1], color[2], color[3]) };
    }

    unsafe fn draw(&mut self, first_vertex: u32, vertex_count: u32, first_instance: u32, instance_count: u32) {
        let Some(prim) = self.state.primitive else {
            return;
        };
        self.bind_textures();
        self.write_first_instance(first_instance);
        let c = self.cmd();
        unsafe { dkCmdBufDraw(c, prim, vertex_count, instance_count, first_vertex, first_instance) };
    }
    unsafe fn draw_indexed(
        &mut self,
        first_index: u32,
        index_count: u32,
        base_vertex: i32,
        first_instance: u32,
        instance_count: u32,
    ) {
        let Some(prim) = self.state.primitive else {
            return;
        };
        self.bind_textures();
        self.write_first_instance(first_instance);
        let c = self.cmd();
        let restart_index = if self.state.index_format == Some(DkIdxFormat::DkIdxFormat_Uint16) {
            0xffff
        } else {
            0xffff_ffff
        };
        unsafe {
            dkCmdBufSetPrimitiveRestart(c, self.state.strip, restart_index);
            dkCmdBufDrawIndexed(
                c,
                prim,
                index_count,
                instance_count,
                first_index,
                base_vertex,
                first_instance,
            );
        }
    }
    unsafe fn draw_mesh_tasks(&mut self, group_count_x: u32, group_count_y: u32, group_count_z: u32) {}
    unsafe fn draw_indirect(&mut self, buffer: &Buffer, offset: wgt::BufferAddress, draw_count: u32) {
        let Some(prim) = self.state.primitive else {
            return;
        };
        self.bind_textures();
        self.write_first_instance(0);
        for i in 0..draw_count as u64 {
            let c = self.cmd();
            self.indirect();
            unsafe { dkCmdBufDrawIndirect(c, prim, buffer.gpu + offset + i * 16) };
        }
    }
    unsafe fn draw_indexed_indirect(&mut self, buffer: &Buffer, offset: wgt::BufferAddress, draw_count: u32) {
        let Some(prim) = self.state.primitive else {
            return;
        };
        self.bind_textures();
        self.write_first_instance(0);
        let c = self.cmd();
        let restart_index = if self.state.index_format == Some(DkIdxFormat::DkIdxFormat_Uint16) {
            0xffff
        } else {
            0xffff_ffff
        };
        unsafe { dkCmdBufSetPrimitiveRestart(c, self.state.strip, restart_index) };
        for i in 0..draw_count as u64 {
            let c = self.cmd();
            self.indirect();
            unsafe { dkCmdBufDrawIndexedIndirect(c, prim, buffer.gpu + offset + i * 20) };
        }
    }
    unsafe fn draw_mesh_tasks_indirect(&mut self, buffer: &Buffer, offset: wgt::BufferAddress, draw_count: u32) {}
    unsafe fn draw_indirect_count(
        &mut self,
        buffer: &Buffer,
        offset: wgt::BufferAddress,
        count_buffer: &Buffer,
        count_offset: wgt::BufferAddress,
        max_count: u32,
    ) {
    }
    unsafe fn draw_indexed_indirect_count(
        &mut self,
        buffer: &Buffer,
        offset: wgt::BufferAddress,
        count_buffer: &Buffer,
        count_offset: wgt::BufferAddress,
        max_count: u32,
    ) {
    }
    unsafe fn draw_mesh_tasks_indirect_count(
        &mut self,
        buffer: &Buffer,
        offset: wgt::BufferAddress,
        count_buffer: &Buffer,
        count_offset: wgt::BufferAddress,
        max_count: u32,
    ) {
    }

    unsafe fn begin_compute_pass(&mut self, desc: &hal::ComputePassDescriptor<Resource>) {
        self.state.compute = true;
        self.state.textures_dirty = true;
    }
    unsafe fn end_compute_pass(&mut self) {
        self.state.compute = false;
        self.state.textures_dirty = true;
    }

    unsafe fn set_compute_pipeline(&mut self, p: &ComputePipeline) {
        let c = self.cmd();
        let cs: *const DkShader = &*p.cs.shader;
        unsafe { dkCmdBufBindShaders(c, DkStageFlag_Compute, &cs, 1) };
        if p.push_constants {
            self.bind_push_constants();
        }
        self.state.sampling = p.sampling.clone();
        self.state.textures_dirty = true;
    }

    unsafe fn dispatch_workgroups(&mut self, count: [u32; 3]) {
        self.bind_textures();
        let c = self.cmd();
        unsafe { dkCmdBufDispatchCompute(c, count[0], count[1], count[2]) };
    }
    unsafe fn dispatch_workgroups_indirect(&mut self, buffer: &Buffer, offset: wgt::BufferAddress) {
        self.bind_textures();
        let c = self.cmd();
        self.indirect();
        unsafe { dkCmdBufDispatchComputeIndirect(c, buffer.gpu + offset) };
    }

    unsafe fn begin_ray_tracing_pass(&mut self, _desc: &hal::RayTracingPassDescriptor) {}
    unsafe fn end_ray_tracing_pass(&mut self) {}
    unsafe fn set_ray_tracing_pipeline(&mut self, _pipeline: &Resource) {}
    unsafe fn trace_rays<'a>(
        &mut self,
        _count: [u32; 3],
        _ray_generation_group_data: hal::PipelineGroupData<'a, Buffer>,
        _miss_group_data: hal::PipelineGroupData<'a, Buffer>,
        _intersection_group_data: hal::PipelineGroupData<'a, Buffer>,
    ) {
    }
    unsafe fn trace_rays_indirect<'a>(
        &mut self,
        _buffer: &Buffer,
        _offset: wgt::BufferAddress,
        _ray_generation_group_data: hal::PipelineGroupData<'a, Buffer>,
        _miss_group_data: hal::PipelineGroupData<'a, Buffer>,
        _intersection_group_data: hal::PipelineGroupData<'a, Buffer>,
    ) {
    }
    unsafe fn set_acceleration_structure_dependencies(
        _command_buffers: &[&CommandBuffer],
        _dependencies: &[&Resource],
    ) {
    }

    unsafe fn build_acceleration_structures<'a, T>(&mut self, _descriptor_count: u32, descriptors: T)
    where
        Api: 'a,
        T: IntoIterator<Item = hal::BuildAccelerationStructureDescriptor<'a, Buffer, Resource>>,
    {
    }

    unsafe fn place_acceleration_structure_barrier(&mut self, _barriers: hal::AccelerationStructureBarrier) {}

    unsafe fn copy_acceleration_structure_to_acceleration_structure(
        &mut self,
        src: &Resource,
        dst: &Resource,
        copy: wgt::AccelerationStructureCopy,
    ) {
    }
}
