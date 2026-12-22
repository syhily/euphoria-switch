use std::string::String;
use std::sync::Arc;
use std::vec::Vec;

use parking_lot::Mutex;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::Api;
use crate::deko3d::CODE_MEMORY_SIZE;
use crate::deko3d::DeviceResult;
use crate::deko3d::MAX_IMAGES;
use crate::deko3d::MAX_SAMPLERS;
use crate::deko3d::ZEROS_SIZE;
use crate::deko3d::align_up;
use crate::deko3d::buffer;
use crate::deko3d::conv;
use crate::deko3d::debug_callback;
use crate::deko3d::device::Device;
use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkDevice;
use crate::deko3d::ffi::DkDeviceMaker;
use crate::deko3d::ffi::DkImage;
use crate::deko3d::ffi::DkImageDescriptor;
use crate::deko3d::ffi::DkImageFormat;
use crate::deko3d::ffi::DkImageLayout;
use crate::deko3d::ffi::DkImageLayoutMaker;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkMemBlockFlags_Code;
use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_ZeroFillInit;
use crate::deko3d::ffi::DkQueueFlags_Compute;
use crate::deko3d::ffi::DkQueueFlags_Graphics;
use crate::deko3d::ffi::DkQueueFlags_HighPrio;
use crate::deko3d::ffi::DkQueueMaker;
use crate::deko3d::ffi::DkSampler;
use crate::deko3d::ffi::DkSamplerDescriptor;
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
use crate::deko3d::inline::dkDeviceMakerDefaults;
use crate::deko3d::inline::dkImageLayoutMakerDefaults;
use crate::deko3d::inline::dkImageViewDefaults;
use crate::deko3d::inline::dkQueueMakerDefaults;
use crate::deko3d::inline::dkSamplerDefaults;
use crate::deko3d::mem_block;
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
        backend: wgt::Backend::Gl, /* External constraint: matches Api::VARIANT so wgpu_core::Device::backend()
                                    * selects this HAL instance */
        device_pci_bus_id: String::new(),
        subgroup_min_size: 1,
        subgroup_max_size: 1,
        transient_saves_memory: None,
        limit_bucket: None,
    }
}

pub(crate) const FEATURES: wgt::Features = wgt::Features::TEXTURE_COMPRESSION_BC
    .union(wgt::Features::DEPTH32FLOAT_STENCIL8)
    .union(wgt::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
    .union(wgt::Features::FLOAT32_FILTERABLE)
    .union(wgt::Features::RG11B10UFLOAT_RENDERABLE)
    .union(wgt::Features::DEPTH_CLIP_CONTROL);

pub(crate) fn capabilities() -> hal::Capabilities {
    let limits = wgt::Limits {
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
        max_vertex_attributes: 32,
        max_uniform_buffer_binding_size: 64 * 1024,
        max_buffer_size: 1 << 30,
        max_storage_buffer_binding_size: 1 << 30,
        min_uniform_buffer_offset_alignment: 256,
        min_storage_buffer_offset_alignment: 32,
        ..wgt::Limits::default()
    };
    let mut downlevel = wgt::DownlevelCapabilities::default();
    downlevel.flags.remove(wgt::DownlevelFlags::INDIRECT_EXECUTION);
    hal::Capabilities {
        limits,
        alignments: hal::Alignments {
            buffer_copy_offset: wgt::BufferSize::new(4).expect("non-zero alignment constant"),
            buffer_copy_pitch: wgt::BufferSize::new(4).expect("non-zero alignment constant"),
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
        features: wgt::Features,
        _limits: &wgt::Limits,
        _memory_hints: &wgt::MemoryHints,
    ) -> DeviceResult<hal::OpenDevice<Api>> {
        let mut dm = unsafe { core::mem::zeroed::<DkDeviceMaker>() };

        unsafe { dkDeviceMakerDefaults(&mut dm) };
        dm.cbDebug = Some(debug_callback);
        let device = unsafe { dkDeviceCreate(&dm) };
        if device.is_null() {
            return Err(hal::DeviceError::Lost);
        }
        let mut qm = unsafe { core::mem::zeroed::<DkQueueMaker>() };
        unsafe { dkQueueMakerDefaults(&mut qm, device) };
        qm.flags = DkQueueFlags_Graphics | DkQueueFlags_Compute | DkQueueFlags_HighPrio;
        let queue = unsafe { dkQueueCreate(&qm) };
        let zeros = unsafe {
            mem_block(
                device,
                ZEROS_SIZE,
                DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached | DkMemBlockFlags_ZeroFillInit,
            )
        };
        let plain = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached;
        let code = unsafe { mem_block(device, CODE_MEMORY_SIZE, plain | DkMemBlockFlags_Code) };
        let size_of_set = |n: u32, t: usize| align_up(n as u64 * t as u64, DK_MEMBLOCK_ALIGNMENT as u64) as u32;
        let images = unsafe {
            mem_block(
                device,
                size_of_set(MAX_IMAGES, core::mem::size_of::<DkImageDescriptor>()),
                plain,
            )
        };
        let samplers = unsafe {
            mem_block(
                device,
                size_of_set(MAX_SAMPLERS, core::mem::size_of::<DkSamplerDescriptor>()),
                plain,
            )
        };
        let ubo = unsafe { mem_block(device, DK_MEMBLOCK_ALIGNMENT, plain) };
        let (false, Some(zeros), Some(code), Some(images), Some(samplers), Some(ubo)) =
            (queue.is_null(), zeros, code, images, samplers, ubo)
        else {
            unsafe { dkDeviceDestroy(device) };
            return Err(hal::DeviceError::OutOfMemory);
        };
        let placeholder_mem = unsafe {
            mem_block(
                device,
                DK_MEMBLOCK_ALIGNMENT,
                DkMemBlockFlags_GpuCached | crate::deko3d::ffi::DkMemBlockFlags_Image,
            )
        };
        let Some(placeholder_mem) = placeholder_mem else {
            unsafe {
                dkMemBlockDestroy(ubo);
                dkMemBlockDestroy(samplers);
                dkMemBlockDestroy(images);
                dkMemBlockDestroy(code);
                dkMemBlockDestroy(zeros);
                dkQueueDestroy(queue);
                dkDeviceDestroy(device);
            }
            return Err(hal::DeviceError::OutOfMemory);
        };
        unsafe {
            init_placeholder_descriptors(device, images, samplers, placeholder_mem);
        }
        let shared = Arc::new(Shared {
            device,
            queue,
            queue_lock: Mutex::new(QueueState::default()),
            zeros,
            code: Mutex::new(CodeMemory {
                mem_block: code,
                used: 0,
                loaded: std::collections::HashMap::new(),
            }),
            descriptors: Mutex::new(Descriptors {
                images,
                samplers,
                free_images: (0..MAX_IMAGES).rev().collect(),
                free_samplers: (1..MAX_SAMPLERS).rev().collect(),
            }),
            ubo,
            placeholder_mem,
            buffers: Mutex::new(buffer::Pool::default()),
        });
        Ok(hal::OpenDevice {
            device: Device { shared: shared.clone() },
            queue: Queue { shared },
        })
    }

    unsafe fn texture_format_capabilities(&self, format: wgt::TextureFormat) -> hal::TextureFormatCapabilities {
        use hal::TextureFormatCapabilities as C;

        if conv::dk_format(format).is_none() {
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
pub struct Adapter;

unsafe fn init_placeholder_descriptors(
    device: DkDevice,
    images: DkMemBlock,
    samplers: DkMemBlock,
    placeholder_mem: DkMemBlock,
) {
    unsafe {
        let mut maker = core::mem::zeroed::<DkImageLayoutMaker>();
        dkImageLayoutMakerDefaults(&mut maker, device);
        maker.format = DkImageFormat::DkImageFormat_RGBA8_Unorm;
        maker.dimensions = [1, 1, 1];
        let mut layout = core::mem::zeroed::<DkImageLayout>();
        dkImageLayoutInitialize(&mut layout, &maker);
        let mut image = core::mem::zeroed::<DkImage>();
        dkImageInitialize(&mut image, &layout, placeholder_mem, 0);
        let cpu = dkMemBlockGetCpuAddr(placeholder_mem).cast::<u32>();
        *cpu = 0;

        let mut view = core::mem::zeroed::<DkImageView>();
        dkImageViewDefaults(&mut view, &image);
        let img_desc = dkMemBlockGetCpuAddr(images).cast::<DkImageDescriptor>();
        dkImageDescriptorInitialize(img_desc, &view, false, false);

        let mut sampler = core::mem::zeroed::<DkSampler>();
        dkSamplerDefaults(&mut sampler);
        let smp_desc = dkMemBlockGetCpuAddr(samplers).cast::<DkSamplerDescriptor>();
        dkSamplerDescriptorInitialize(smp_desc, &sampler);
    }
}
