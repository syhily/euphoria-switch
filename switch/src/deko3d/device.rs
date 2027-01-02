use core::ops::Range;
use core::ptr;
use core::time::Duration;
use std::boxed::Box;
use std::string::String;
use std::sync::Arc;
use std::vec::Vec;

use parking_lot::Mutex;
use wgpu_hal as hal;
use wgpu_hal::TlasInstance;
use wgpu_types as wgt;

use crate::deko3d::Api;
use crate::deko3d::BindGroup;
use crate::deko3d::BindGroupLayout;
use crate::deko3d::Buffer;
use crate::deko3d::CommandEncoder;
use crate::deko3d::ComputePipeline;
use crate::deko3d::DRIVER_UBO_SIZE;
use crate::deko3d::DeviceResult;
use crate::deko3d::Fence;
use crate::deko3d::MAX_IMAGES;
use crate::deko3d::MAX_SAMPLERS;
use crate::deko3d::PipelineLayout;
use crate::deko3d::Queue;
use crate::deko3d::RenderPipeline;
use crate::deko3d::Resource;
use crate::deko3d::Sampler;
use crate::deko3d::ShaderModule;
use crate::deko3d::Shared;
use crate::deko3d::Texture;
use crate::deko3d::TextureView;
use crate::deko3d::ZEROS_SIZE;
use crate::deko3d::align_up;
use crate::deko3d::command;
use crate::deko3d::conv;
use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkDsSource;
use crate::deko3d::ffi::DkImage;
use crate::deko3d::ffi::DkImageFlags_CustomTileSize;
use crate::deko3d::ffi::DkImageFlags_HwCompression;
use crate::deko3d::ffi::DkImageFlags_Usage2DEngine;
use crate::deko3d::ffi::DkImageFlags_UsageLoadStore;
use crate::deko3d::ffi::DkImageFlags_UsageRender;
use crate::deko3d::ffi::DkImageLayout;
use crate::deko3d::ffi::DkImageLayoutMaker;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkResult;
use crate::deko3d::ffi::DkTileSize;
use crate::deko3d::ffi::dkFenceWait;
use crate::deko3d::ffi::dkImageInitialize;
use crate::deko3d::ffi::dkImageLayoutGetAlignment;
use crate::deko3d::ffi::dkImageLayoutGetSize;
use crate::deko3d::ffi::dkImageLayoutInitialize;
use crate::deko3d::ffi::dkMemBlockFlushCpuCache;
use crate::deko3d::ffi::dkMemBlockGetGpuAddr;
use crate::deko3d::shared::Pending;
use crate::deko3d::texture::ImagePool;

// External constraint: wgpu-hal trait signatures include parameters that deko3d does not consume.
#[allow(unused_variables)]
impl hal::Device for Device {
    type A = Api;

    unsafe fn create_buffer(&self, desc: &hal::BufferDescriptor) -> DeviceResult<(Buffer, wgt::BufferAddress)> {
        // SAFETY: The live HAL device and its pool outlive this buffer allocation.
        let buffer = unsafe { Buffer::new(&self.shared, desc) }?;
        Ok((buffer, desc.size))
    }

    unsafe fn destroy_buffer(&self, buffer: Buffer) {
        // SAFETY: The HAL guarantees all GPU operations using this allocation have completed.
        unsafe { buffer.free() };
    }
    unsafe fn add_raw_buffer(&self, _buffer: &Buffer) {}

    unsafe fn map_buffer(&self, buffer: &Buffer, range: hal::MemoryRange) -> DeviceResult<hal::BufferMapping> {
        Ok(hal::BufferMapping {
            ptr: ptr::NonNull::new(buffer.ptr(&range)).ok_or(hal::DeviceError::OutOfMemory)?,
            is_coherent: !buffer.cpu_cached,
        })
    }
    unsafe fn unmap_buffer(&self, buffer: &Buffer) {}
    unsafe fn flush_mapped_ranges<I>(&self, buffer: &Buffer, ranges: I)
    where
        I: Iterator<Item = hal::MemoryRange>,
    {
        for range in ranges {
            if let Some((block, offset, size)) = buffer.cache_range(&range) {
                // SAFETY: cache_range only returns CpuCached blocks and a range inside this buffer's mapping.
                unsafe { dkMemBlockFlushCpuCache(block, offset, size) };
            }
        }
    }
    unsafe fn invalidate_mapped_ranges<I>(&self, buffer: &Buffer, ranges: I)
    where
        I: Iterator<Item = hal::MemoryRange>,
    {
        let _ = (buffer, ranges);
    }

    unsafe fn create_texture(&self, desc: &hal::TextureDescriptor) -> DeviceResult<Texture> {
        let dk = self.shared.device;
        if desc.format.is_compressed() {
            return Err(hal::DeviceError::Unexpected);
        }
        let format = conv::dk_format(desc.format).ok_or(hal::DeviceError::Unexpected)?;
        let mut maker = DkImageLayoutMaker::defaults(dk);
        maker.type_ = conv::image_type(desc);
        maker.format = format;
        maker.msMode = conv::ms_mode(desc.sample_count);
        maker.mipLevels = desc.mip_level_count;
        maker.dimensions = [
            desc.size.width,
            if desc.dimension == wgt::TextureDimension::D1 {
                1
            } else {
                desc.size.height
            },
            desc.size.depth_or_array_layers,
        ];
        let render_usage =
            wgt::TextureUses::COLOR_TARGET | wgt::TextureUses::DEPTH_READ | wgt::TextureUses::DEPTH_WRITE;

        if desc.usage.intersects(render_usage) {
            maker.flags |= DkImageFlags_UsageRender;
        }
        if desc.usage.intersects(
            wgt::TextureUses::STORAGE_READ_ONLY
                | wgt::TextureUses::STORAGE_WRITE_ONLY
                | wgt::TextureUses::STORAGE_READ_WRITE,
        ) {
            maker.flags |= DkImageFlags_UsageLoadStore;
        }

        if desc.usage.contains(wgt::TextureUses::COLOR_TARGET)
            && !desc.format.is_depth_stencil_format()
            && desc.dimension == wgt::TextureDimension::D2
        {
            maker.flags |= DkImageFlags_Usage2DEngine;
        }

        if !desc.usage.intersects(render_usage) && desc.dimension == wgt::TextureDimension::D2 && desc.sample_count == 1
        {
            let (_, block_height) = desc.format.block_dimensions();
            let gobs = desc.size.height.div_ceil(block_height).div_ceil(8);
            maker.flags |= DkImageFlags_CustomTileSize;
            maker.__bindgen_anon_1.tileSize = match gobs {
                0..=1 => DkTileSize::DkTileSize_OneGob,
                2 => DkTileSize::DkTileSize_TwoGobs,
                3..=4 => DkTileSize::DkTileSize_FourGobs,
                5..=8 => DkTileSize::DkTileSize_EightGobs,
                _ => DkTileSize::DkTileSize_SixteenGobs,
            };
        }

        if desc.usage.intersects(render_usage) && maker.flags & DkImageFlags_UsageLoadStore == 0 {
            maker.flags |= DkImageFlags_HwCompression;
        }

        let mut layout = DkImageLayout::default();
        // SAFETY: The format and dimensions describe a supported layout on a live device.
        unsafe { dkImageLayoutInitialize(&mut layout, &maker) };
        // SAFETY: The layout was initialized by deko3d for this image.
        let alignment = (unsafe { dkImageLayoutGetAlignment(&layout) } as u64).max(DK_MEMBLOCK_ALIGNMENT as u64);
        // SAFETY: The layout was initialized by deko3d for this image.
        let size = align_up(unsafe { dkImageLayoutGetSize(&layout) }, alignment);
        let size = u32::try_from(size).map_err(|_| hal::DeviceError::OutOfMemory)?;
        let memory = ImagePool::allocate(&self.shared, size, alignment).ok_or(hal::DeviceError::OutOfMemory)?;
        crate::deko3d::memory::note_texture(true);
        let mut image = Box::new(DkImage::default());
        // SAFETY: The reserved range covers the layout and its offset satisfies dkImageLayoutGetAlignment.
        unsafe { dkImageInitialize(&mut *image, &layout, memory.block, memory.offset) };
        Ok(Texture {
            image,
            mem_block: Some(memory),
            _shared: Some(self.shared.clone()),
            format: desc.format,
            samples: desc.sample_count,
            is_3d: desc.dimension == wgt::TextureDimension::D3,
            layers: if desc.dimension == wgt::TextureDimension::D3 {
                1
            } else {
                desc.size.depth_or_array_layers
            },
            slot: None,
        })
    }
    unsafe fn destroy_texture(&self, texture: Texture) {
        crate::deko3d::memory::note_texture(false);
        if let Some(memory) = texture.mem_block {
            ImagePool::release(&self.shared, memory);
        }
    }
    unsafe fn add_raw_texture(&self, _texture: &Texture) {}

    unsafe fn create_texture_view(
        &self,
        texture: &Texture,
        desc: &hal::TextureViewDescriptor,
    ) -> DeviceResult<TextureView> {
        let mut view = DkImageView::defaults(&*texture.image);
        view.type_ = conv::view_type(desc.dimension, texture.samples > 1);
        if desc.format != texture.format {
            view.format = conv::dk_format(desc.format).ok_or(hal::DeviceError::Unexpected)?;
        }
        if desc.range.aspect == wgt::TextureAspect::StencilOnly {
            view.dsSource = DkDsSource::DkDsSource_Stencil;
        }
        let mip = desc.range.base_mip_level;
        view.mipLevelOffset = mip as u8;
        view.mipLevelCount = desc.range.mip_level_count.unwrap_or(0) as u8;

        if texture.layers > 1 {
            view.layerOffset = desc.range.base_array_layer as u16;
            view.layerCount = desc.range.array_layer_count.unwrap_or(0) as u16;
        }
        let storage = wgt::TextureUses::STORAGE_READ_ONLY
            | wgt::TextureUses::STORAGE_WRITE_ONLY
            | wgt::TextureUses::STORAGE_READ_WRITE;
        let mut pool = self.shared.descriptors.lock();
        let descriptor = if desc.usage.contains(wgt::TextureUses::RESOURCE) {
            Some(pool.new_image(&view, false).ok_or(hal::DeviceError::OutOfMemory)?)
        } else {
            None
        };
        let storage_descriptor = if desc.usage.intersects(storage) {
            let Some(id) = pool.new_image(&view, true) else {
                if let Some(id) = descriptor {
                    pool.free_images.release(id);
                    crate::deko3d::memory::note_descriptor(crate::deko3d::memory::DescriptorKind::Image, -1);
                }
                return Err(hal::DeviceError::OutOfMemory);
            };
            Some(id)
        } else {
            None
        };
        crate::deko3d::memory::note_texture_view(true);
        Ok(TextureView {
            view,
            descriptor,
            storage_descriptor,
            format: desc.format,
        })
    }
    unsafe fn destroy_texture_view(&self, view: TextureView) {
        crate::deko3d::memory::note_texture_view(false);
        let mut pool = self.shared.descriptors.lock();
        for id in [view.descriptor, view.storage_descriptor].into_iter().flatten() {
            pool.free_images.release(id);
            crate::deko3d::memory::note_descriptor(crate::deko3d::memory::DescriptorKind::Image, -1);
        }
    }
    unsafe fn create_sampler(&self, desc: &hal::SamplerDescriptor) -> DeviceResult<Sampler> {
        self.new_sampler(desc)
    }
    unsafe fn destroy_sampler(&self, sampler: Sampler) {
        self.shared.descriptors.lock().free_samplers.release(sampler.descriptor);
        crate::deko3d::memory::note_descriptor(crate::deko3d::memory::DescriptorKind::Sampler, -1);
    }
    unsafe fn create_command_encoder(
        &self,
        desc: &hal::CommandEncoderDescriptor<Queue>,
    ) -> DeviceResult<CommandEncoder> {
        let c = &self.shared;
        let d = c.descriptors.lock();
        // SAFETY: Descriptor sets, zeros and uniform blocks are owned by the same live device as the encoder.
        unsafe {
            CommandEncoder::new(
                self.shared.clone(),
                command::DeviceAddrs {
                    zeros: (dkMemBlockGetGpuAddr(c.zeros), ZEROS_SIZE),
                    images: (dkMemBlockGetGpuAddr(d.images), MAX_IMAGES),
                    samplers: (dkMemBlockGetGpuAddr(d.samplers), MAX_SAMPLERS),
                    ubo: (dkMemBlockGetGpuAddr(c.ubo), DRIVER_UBO_SIZE),
                },
            )
        }
    }

    unsafe fn create_bind_group_layout(&self, desc: &hal::BindGroupLayoutDescriptor) -> DeviceResult<BindGroupLayout> {
        Ok(self.new_bind_group_layout(desc))
    }
    unsafe fn destroy_bind_group_layout(&self, bg_layout: BindGroupLayout) {}
    unsafe fn create_pipeline_layout(
        &self,
        desc: &hal::PipelineLayoutDescriptor<BindGroupLayout>,
    ) -> DeviceResult<PipelineLayout> {
        Ok(self.new_pipeline_layout(desc))
    }
    unsafe fn destroy_pipeline_layout(&self, pipeline_layout: PipelineLayout) {}
    unsafe fn create_bind_group(
        &self,
        desc: &hal::BindGroupDescriptor<BindGroupLayout, Buffer, Sampler, TextureView, Resource>,
    ) -> DeviceResult<BindGroup> {
        self.new_bind_group(desc)
    }
    unsafe fn destroy_bind_group(&self, group: BindGroup) {}

    unsafe fn create_shader_module(
        &self,
        desc: &hal::ShaderModuleDescriptor,
        shader: hal::ShaderInput,
    ) -> Result<ShaderModule, hal::ShaderError> {
        match shader {
            hal::ShaderInput::Naga(naga) => Ok(ShaderModule { naga }),
            _ => Err(hal::ShaderError::Compilation(String::from(
                "deko3d takes naga modules only",
            ))),
        }
    }
    unsafe fn destroy_shader_module(&self, module: ShaderModule) {}
    unsafe fn create_render_pipeline(
        &self,
        desc: &hal::RenderPipelineDescriptor<PipelineLayout, ShaderModule, Resource>,
    ) -> Result<RenderPipeline, hal::PipelineError> {
        self.new_render_pipeline(desc)
    }
    unsafe fn destroy_render_pipeline(&self, pipeline: RenderPipeline) {}
    unsafe fn create_compute_pipeline(
        &self,
        desc: &hal::ComputePipelineDescriptor<PipelineLayout, ShaderModule, Resource>,
    ) -> Result<ComputePipeline, hal::PipelineError> {
        self.new_compute_pipeline(desc)
    }
    unsafe fn destroy_compute_pipeline(&self, pipeline: ComputePipeline) {}
    unsafe fn create_pipeline_cache(
        &self,
        desc: &hal::PipelineCacheDescriptor<'_>,
    ) -> Result<Resource, hal::PipelineCacheError> {
        Ok(Resource)
    }
    unsafe fn destroy_pipeline_cache(&self, cache: Resource) {}

    unsafe fn create_query_set(&self, desc: &wgt::QuerySetDescriptor<hal::Label>) -> DeviceResult<Resource> {
        Err(hal::DeviceError::Unexpected)
    }
    unsafe fn destroy_query_set(&self, set: Resource) {}
    unsafe fn create_fence(&self) -> DeviceResult<Fence> {
        Ok(Fence {
            state: Mutex::new(Pending::default()),
        })
    }
    unsafe fn destroy_fence(&self, fence: Fence) {}
    unsafe fn get_fence_value(&self, fence: &Fence) -> DeviceResult<hal::FenceValue> {
        Ok(fence.poll())
    }
    unsafe fn wait(&self, fence: &Fence, value: hal::FenceValue, timeout: Option<Duration>) -> DeviceResult<bool> {
        if fence.poll() >= value {
            return Ok(true);
        }
        let ns = timeout.map_or(5_000_000_000, |t| i64::try_from(t.as_nanos()).unwrap_or(i64::MAX));
        {
            let mut state = fence.state.lock();
            let Some((_, dk)) = state.in_flight.iter_mut().find(|(v, _)| *v >= value) else {
                return Ok(false);
            };
            loop {
                // SAFETY: The pending fence is owned under the lock and was signaled by the device queue.
                match unsafe { dkFenceWait(&mut **dk, ns) } {
                    DkResult::DkResult_Success => break,
                    DkResult::DkResult_Timeout if timeout.is_some() => return Ok(false),
                    DkResult::DkResult_Timeout => {
                        // SAFETY: Device ownership keeps the deko3d queue valid throughout the fence wait.
                        if unsafe { crate::deko3d::ffi::dkQueueIsInErrorState(self.shared.queue) } {
                            return Err(hal::DeviceError::Lost);
                        }
                    }
                    _ => return Err(hal::DeviceError::Lost),
                }
            }
        }
        Ok(fence.poll() >= value)
    }

    unsafe fn start_graphics_debugger_capture(&self) -> bool {
        false
    }
    unsafe fn stop_graphics_debugger_capture(&self) {}
    unsafe fn create_acceleration_structure(
        &self,
        desc: &hal::AccelerationStructureDescriptor,
    ) -> DeviceResult<Resource> {
        Err(hal::DeviceError::Unexpected)
    }
    unsafe fn get_acceleration_structure_build_sizes<'a>(
        &self,
        _desc: &hal::GetAccelerationStructureBuildSizesDescriptor<'a, Buffer>,
    ) -> hal::AccelerationStructureBuildSizes {
        Default::default()
    }
    unsafe fn get_acceleration_structure_device_address(
        &self,
        _acceleration_structure: &Resource,
    ) -> wgt::BufferAddress {
        Default::default()
    }
    unsafe fn destroy_acceleration_structure(&self, _acceleration_structure: Resource) {}

    unsafe fn create_ray_tracing_pipeline(
        &self,
        _desc: &hal::RayTracingPipelineDescriptor<PipelineLayout, ShaderModule, Resource>,
    ) -> Result<Resource, hal::PipelineError> {
        Err(hal::PipelineError::Linkage(
            wgt::ShaderStages::empty(),
            String::from("deko3d has no ray tracing"),
        ))
    }

    unsafe fn destroy_ray_tracing_pipeline(&self, _pipeline: Resource) {}

    unsafe fn get_raytracing_pipeline_group_data(
        &self,
        _pipeline: &Resource,
        _groups: Range<u32>,
    ) -> DeviceResult<Vec<u8>> {
        Err(hal::DeviceError::Unexpected)
    }

    fn tlas_instance_to_bytes(&self, instance: TlasInstance, to_extend: &mut Vec<u8>) {
        to_extend.extend_from_slice(&[]);
    }

    fn get_internal_counters(&self) -> wgt::HalCounters {
        let stats = crate::deko3d::memory::memory_stats();
        let counters = wgt::HalCounters::default();
        counters.textures.set(stats.textures as isize);
        counters.texture_views.set(stats.texture_views as isize);
        counters
    }

    fn check_if_oom(&self) -> DeviceResult<()> {
        Ok(())
    }
}

#[derive(Debug)]
pub struct Device {
    pub(crate) shared: Arc<Shared>,
}
