use core::ptr::NonNull;
use std::string::String;
use std::sync::Arc;
use std::vec::Vec;

use parking_lot::Mutex;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::Api;
use crate::deko3d::DeviceResult;
use crate::deko3d::MAX_IMAGES;
use crate::deko3d::MAX_SAMPLERS;
use crate::deko3d::buffer;
use crate::deko3d::conv;
use crate::deko3d::debug_callback;
use crate::deko3d::device::Device;
use crate::deko3d::ffi::DkDevice;
use crate::deko3d::ffi::DkDeviceMaker;
use crate::deko3d::ffi::DkImage;
use crate::deko3d::ffi::DkImageFormat;
use crate::deko3d::ffi::DkImageLayout;
use crate::deko3d::ffi::DkImageLayoutMaker;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkQueueMaker;
use crate::deko3d::ffi::DkSampler;
use crate::deko3d::ffi::dkDeviceCreate;
use crate::deko3d::ffi::dkDeviceDestroy;
use crate::deko3d::ffi::dkImageDescriptorInitialize;
use crate::deko3d::ffi::dkImageInitialize;
use crate::deko3d::ffi::dkImageLayoutInitialize;
use crate::deko3d::ffi::dkMemBlockDestroy;
use crate::deko3d::ffi::dkMemBlockGetCpuAddr;
use crate::deko3d::ffi::dkQueueCreate;
use crate::deko3d::ffi::dkQueueDestroy;
use crate::deko3d::ffi::dkSamplerDescriptorInitialize;
use crate::deko3d::mem_block;
use crate::deko3d::open_plan::OpenPlan;
use crate::deko3d::open_plan::blocks_to_destroy_on_failure;
use crate::deko3d::queue::Queue;
use crate::deko3d::shared::CodeMemory;
use crate::deko3d::shared::Descriptors;
use crate::deko3d::shared::QueueState;
use crate::deko3d::shared::Shared;
use crate::deko3d::surface::Surface;

pub(crate) fn adapter_info() -> wgt::AdapterInfo {
    wgt::AdapterInfo {
        name: String::from("NVIDIA Tegra X1 (deko3d)"),
        vendor: 0x10de,
        device: 0,
        device_type: wgt::DeviceType::IntegratedGpu,
        driver: String::from("deko3d"),
        driver_info: String::from("deko3d"),
        backend: <Api as hal::Api>::VARIANT,
        device_pci_bus_id: String::new(),
        subgroup_min_size: 1,
        subgroup_max_size: 1,
        transient_saves_memory: None,
        limit_bucket: None,
    }
}

pub(crate) const FEATURES: wgt::Features = wgt::Features::DEPTH32FLOAT_STENCIL8
    .union(wgt::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
    .union(wgt::Features::FLOAT32_FILTERABLE)
    .union(wgt::Features::RG11B10UFLOAT_RENDERABLE)
    .union(wgt::Features::DEPTH_CLIP_CONTROL);

pub(crate) fn limits() -> wgt::Limits {
    wgt::Limits {
        max_texture_dimension_1d: 16384,
        max_texture_dimension_2d: 16384,
        max_texture_dimension_3d: 2048,
        max_texture_array_layers: 2048,
        max_uniform_buffers_per_shader_stage: 14,
        max_storage_buffers_per_shader_stage: 16,
        max_sampled_textures_per_shader_stage: 32,
        max_samplers_per_shader_stage: 32,
        max_storage_textures_per_shader_stage: 8,
        max_vertex_buffers: 16,
        max_vertex_attributes: 16,
        max_uniform_buffer_binding_size: 64 * 1024,
        max_buffer_size: 1 << 30,
        max_storage_buffer_binding_size: 1 << 30,
        min_uniform_buffer_offset_alignment: 256,
        min_storage_buffer_offset_alignment: 32,
        ..wgt::Limits::default()
    }
}

pub(crate) fn capabilities() -> hal::Capabilities {
    let limits = limits();
    let mut downlevel = wgt::DownlevelCapabilities::default();
    downlevel.flags.remove(wgt::DownlevelFlags::INDIRECT_EXECUTION);
    hal::Capabilities {
        limits,
        alignments: hal::Alignments {
            buffer_copy_offset: wgt::BufferSize::new(256).expect("non-zero alignment constant"),
            buffer_copy_pitch: wgt::BufferSize::new(256).expect("non-zero alignment constant"),
            uniform_bounds_check_alignment: wgt::BufferSize::new(16).expect("non-zero alignment constant"),
            raw_tlas_instance_size: 0,
            ray_tracing_scratch_buffer_alignment: 1,
            ray_tracing_pipeline_data_offset_alignment: 1,
            ray_tracing_pipeline_group_data_alignment: 1,
            ray_tracing_pipeline_group_data_size: 0,
        },
        downlevel,
        cooperative_matrix_properties: Vec::new(),
        ray_tracing_invocation_reorder_mode: wgt::RayTracingInvocationReorderMode::None,
    }
}

const SURFACE_FORMATS: [wgt::TextureFormat; 2] = [wgt::TextureFormat::Rgba8UnormSrgb, wgt::TextureFormat::Rgba8Unorm];

impl Adapter {
    unsafe fn open_plan(&self, plan: &OpenPlan) -> DeviceResult<hal::OpenDevice<Api>> {
        // SAFETY: deko3d copies the maker values; all six blocks are owned until device teardown or rollback.
        unsafe {
            let mut dm = DkDeviceMaker::defaults();
            dm.cbDebug = Some(debug_callback);
            crate::deko3d::allocator::configure(&mut dm);
            let device = dkDeviceCreate(&dm);
            if device.is_null() {
                return Err(hal::DeviceError::Lost);
            }
            let mut qm = DkQueueMaker::defaults(device);
            qm.flags = plan.queue_flags;
            qm.perWarpScratchMemorySize = plan.queue_scratch_per_warp;
            let queue = dkQueueCreate(&qm);
            if queue.is_null() {
                dkDeviceDestroy(device);
                return Err(hal::DeviceError::OutOfMemory);
            }

            let mut handles: [Option<DkMemBlock>; 6] = [None, None, None, None, None, None];
            for (index, spec) in plan.blocks.iter().enumerate() {
                match mem_block(device, spec.size, spec.flags) {
                    Some(block) => handles[index] = Some(block),
                    None => {
                        for block in blocks_to_destroy_on_failure(&handles) {
                            dkMemBlockDestroy(*block);
                        }
                        dkQueueDestroy(queue);
                        dkDeviceDestroy(device);
                        return Err(hal::DeviceError::OutOfMemory);
                    }
                }
            }
            let [
                Some(zeros),
                Some(code),
                Some(images),
                Some(samplers),
                Some(ubo),
                Some(placeholder_mem),
            ] = handles
            else {
                return Err(hal::DeviceError::OutOfMemory);
            };
            if init_placeholder_descriptors(device, images, samplers, placeholder_mem).is_err() {
                for block in blocks_to_destroy_on_failure(&handles) {
                    dkMemBlockDestroy(*block);
                }
                dkQueueDestroy(queue);
                dkDeviceDestroy(device);
                return Err(hal::DeviceError::Unexpected);
            }
            Ok(build_open_device(
                device,
                queue,
                plan.queue_scratch_per_warp,
                self.0.clone(),
                AllocatedBlocks {
                    zeros,
                    code,
                    images,
                    samplers,
                    ubo,
                    placeholder_mem,
                },
            ))
        }
    }
}

struct AllocatedBlocks {
    zeros: DkMemBlock,
    code: DkMemBlock,
    images: DkMemBlock,
    samplers: DkMemBlock,
    ubo: DkMemBlock,
    placeholder_mem: DkMemBlock,
}

fn build_open_device(
    device: DkDevice,
    queue: crate::deko3d::ffi::DkQueue,
    queue_scratch_per_warp: u32,
    shaders: crate::deko3d::store::ShaderStore,
    blocks: AllocatedBlocks,
) -> hal::OpenDevice<Api> {
    let shared = Arc::new(Shared {
        shaders,
        device,
        queue,
        queue_lock: Mutex::new(QueueState::default()),
        zeros: blocks.zeros,
        code: Mutex::new(CodeMemory {
            mem_block: blocks.code,
            used: 0,
            queue_scratch_per_warp,
            loaded: std::collections::HashMap::new(),
        }),
        descriptors: Mutex::new(Descriptors {
            images: blocks.images,
            samplers: blocks.samplers,
            free_images: crate::deko3d::slots::SlotPool::new(MAX_IMAGES, true),
            free_samplers: crate::deko3d::slots::SlotPool::new(MAX_SAMPLERS, true),
        }),
        ubo: blocks.ubo,
        placeholder_mem: blocks.placeholder_mem,
        buffers: Mutex::new(buffer::Pool::default()),
        image_pool: Mutex::default(),
    });
    hal::OpenDevice {
        device: Device { shared: shared.clone() },
        queue: Queue { shared },
    }
}

// External constraint: wgpu-hal trait signatures include parameters that deko3d does not consume.
#[allow(unused_variables)]
impl hal::Adapter for Adapter {
    fn get_ordered_buffer_usages(&self) -> wgt::BufferUses {
        wgt::BufferUses::empty()
    }

    fn get_ordered_texture_usages(&self) -> wgt::TextureUses {
        wgt::TextureUses::empty()
    }

    type A = Api;

    unsafe fn open(
        &self,
        _features: wgt::Features,
        _limits: &wgt::Limits,
        _memory_hints: &wgt::MemoryHints,
    ) -> DeviceResult<hal::OpenDevice<Api>> {
        let plan = crate::deko3d::open_plan::build_open_plan();
        // SAFETY: The validated sizes and access flags meet the deko3d block and queue contracts.
        unsafe { self.open_plan(&plan) }
    }

    unsafe fn texture_format_capabilities(&self, format: wgt::TextureFormat) -> hal::TextureFormatCapabilities {
        use hal::TextureFormatCapabilities as C;

        if format.is_compressed() || conv::dk_format(format).is_none() {
            return C::empty();
        }

        use wgt::TextureFormatFeatureFlags as F;
        use wgt::TextureUsages as U;

        let g = format.guaranteed_format_features(FEATURES);
        let (u, f) = (g.allowed_usages, g.flags);
        let mut caps = C::empty();
        caps.set(C::SAMPLED, u.contains(U::TEXTURE_BINDING));
        caps.set(C::COPY_SRC, u.contains(U::COPY_SRC));
        caps.set(C::COPY_DST, u.contains(U::COPY_DST));
        if u.contains(U::RENDER_ATTACHMENT) {
            caps |= if format.is_depth_stencil_format() {
                C::DEPTH_STENCIL_ATTACHMENT
            } else {
                C::COLOR_ATTACHMENT
            };
        }
        caps.set(C::COLOR_ATTACHMENT_BLEND, f.contains(F::BLENDABLE));
        caps.set(C::SAMPLED_LINEAR, f.contains(F::FILTERABLE));
        caps.set(C::MULTISAMPLE_X2, f.contains(F::MULTISAMPLE_X2));
        caps.set(C::MULTISAMPLE_X4, f.contains(F::MULTISAMPLE_X4));
        caps.set(C::MULTISAMPLE_X8, f.contains(F::MULTISAMPLE_X8));
        caps.set(C::MULTISAMPLE_RESOLVE, f.contains(F::MULTISAMPLE_RESOLVE));
        caps.set(C::STORAGE_READ_ONLY, f.contains(F::STORAGE_READ_ONLY));
        caps.set(
            C::STORAGE_WRITE_ONLY,
            f.contains(F::STORAGE_WRITE_ONLY) || u.contains(U::STORAGE_BINDING),
        );
        caps.set(C::STORAGE_READ_WRITE, f.contains(F::STORAGE_READ_WRITE));
        caps
    }

    unsafe fn surface_capabilities(&self, surface: &Surface) -> Option<hal::SurfaceCapabilities> {
        if surface.window.is_null() {
            return None;
        }
        Some(hal::SurfaceCapabilities {
            formats: SURFACE_FORMATS
                .iter()
                .map(|format| wgt::SurfaceFormatCapabilities {
                    format: *format,
                    color_spaces: wgt::SurfaceColorSpaces::SRGB,
                })
                .collect(),
            maximum_frame_latency: 1..=2,
            current_extent: None,
            usage: wgt::TextureUses::COLOR_TARGET | wgt::TextureUses::COPY_SRC | wgt::TextureUses::COPY_DST,
            present_modes: vec![wgt::PresentMode::Fifo, wgt::PresentMode::Immediate],
            composite_alpha_modes: vec![wgt::CompositeAlphaMode::Opaque],
        })
    }

    unsafe fn get_presentation_timestamp(&self) -> wgt::PresentationTimestamp {
        wgt::PresentationTimestamp::INVALID_TIMESTAMP
    }
}

#[derive(Debug)]
pub struct Adapter(pub(crate) crate::deko3d::store::ShaderStore);

unsafe fn init_placeholder_descriptors(
    device: DkDevice,
    images: DkMemBlock,
    samplers: DkMemBlock,
    placeholder_mem: DkMemBlock,
) -> Result<(), hal::DeviceError> {
    // SAFETY: Descriptor slot zero and its CPU-visible RGBA8 image are reserved for the lifetime of the device.
    unsafe {
        let pixel = NonNull::new(dkMemBlockGetCpuAddr(placeholder_mem)).ok_or(hal::DeviceError::Unexpected)?;
        let img_desc_mem = NonNull::new(dkMemBlockGetCpuAddr(images)).ok_or(hal::DeviceError::Unexpected)?;
        let smp_desc_mem = NonNull::new(dkMemBlockGetCpuAddr(samplers)).ok_or(hal::DeviceError::Unexpected)?;

        let mut maker = DkImageLayoutMaker::defaults(device);
        maker.format = DkImageFormat::DkImageFormat_RGBA8_Unorm;
        maker.dimensions = [1, 1, 1];
        let mut layout = DkImageLayout::default();
        dkImageLayoutInitialize(&mut layout, &maker);
        let mut image = DkImage::default();
        dkImageInitialize(&mut image, &layout, placeholder_mem, 0);
        pixel.as_ptr().cast::<u32>().write(0);

        let view = DkImageView::defaults(&image);
        dkImageDescriptorInitialize(img_desc_mem.as_ptr().cast(), &view, false, false);

        let sampler = DkSampler::default();
        dkSamplerDescriptorInitialize(smp_desc_mem.as_ptr().cast(), &sampler);
        Ok(())
    }
}
