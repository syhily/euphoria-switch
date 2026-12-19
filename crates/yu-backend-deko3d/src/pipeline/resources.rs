use std::boxed::Box;
use std::sync::Arc;
use std::vec::Vec;

use naga::back::glsl;
use wgpu_hal as hal;
use wgpu_types as wgt;

use super::convert::compare_op;
use crate::Buffer;
use crate::DK_UNIFORM_BUF_MAX_SIZE;
use crate::Device;
use crate::DkFilter;
use crate::DkMipFilter;
use crate::DkSampler;
use crate::DkWrapMode;
use crate::Resource;
use crate::TextureView;
use crate::dkSamplerDefaults;
use crate::pipeline::BindGroup;
use crate::pipeline::BindGroupLayout;
use crate::pipeline::BoundResource;
use crate::pipeline::GroupLayout;
use crate::pipeline::Kind;
use crate::pipeline::PipelineLayout;
use crate::pipeline::Sampler;

impl Device {
    pub(crate) fn new_bind_group_layout(&self, desc: &hal::BindGroupLayoutDescriptor) -> BindGroupLayout {
        BindGroupLayout {
            entries: Arc::from(desc.entries),
        }
    }

    pub(crate) fn new_pipeline_layout(&self, desc: &hal::PipelineLayoutDescriptor<BindGroupLayout>) -> PipelineLayout {
        let mut counts = [0u8; 5];
        let mut binding_map = glsl::BindingMap::default();
        let mut groups = Vec::with_capacity(desc.bind_group_layouts.len());
        for (g, bgl) in desc.bind_group_layouts.iter().enumerate() {
            let Some(bgl) = *bgl else {
                groups.push(GroupLayout { slots: Box::default() });
                continue;
            };
            let max_binding = bgl.entries.iter().map(|e| e.binding as usize + 1).max().unwrap_or(0);
            let mut slots = vec![!0u8; max_binding].into_boxed_slice();
            for e in bgl.entries.iter() {
                let kind = match e.ty {
                    wgt::BindingType::Buffer {
                        ty: wgt::BufferBindingType::Uniform,
                        ..
                    } => 0,
                    wgt::BindingType::Buffer { .. } => 1,
                    wgt::BindingType::Texture { .. } => 2,
                    wgt::BindingType::Sampler(_) => 3,
                    wgt::BindingType::StorageTexture { .. } => 4,
                    _ => continue,
                };
                slots[e.binding as usize] = counts[kind];
                binding_map.insert(
                    naga::ResourceBinding {
                        group: g as u32,
                        binding: e.binding,
                    },
                    counts[kind],
                );
                counts[kind] += e.count.map_or(1, |c| c.get() as u8);
            }
            groups.push(GroupLayout { slots });
        }
        PipelineLayout {
            groups: groups.into_boxed_slice(),
            binding_map,
        }
    }

    pub(crate) fn new_bind_group(
        &self,
        desc: &hal::BindGroupDescriptor<BindGroupLayout, Buffer, Sampler, TextureView, Resource>,
    ) -> BindGroup {
        let mut resources = Vec::new();
        for entry in desc.entries {
            let Some(layout) = desc.layout.entries.iter().find(|e| e.binding == entry.binding) else {
                continue;
            };
            for k in 0..entry.count.max(1) {
                let i = (entry.resource_index + k) as usize;
                let kind = match layout.ty {
                    wgt::BindingType::Buffer {
                        ty, has_dynamic_offset, ..
                    } => {
                        let b = &desc.buffers[i];
                        let size = b.size.get() as u32;
                        let gpu = b.buffer().gpu + b.offset;
                        if ty == wgt::BufferBindingType::Uniform {
                            Kind::Uniform {
                                gpu,
                                size: size.min(DK_UNIFORM_BUF_MAX_SIZE),
                                dynamic: has_dynamic_offset,
                            }
                        } else {
                            Kind::Storage {
                                gpu,
                                size,
                                dynamic: has_dynamic_offset,
                            }
                        }
                    }
                    wgt::BindingType::Texture { .. } => Kind::SampledTexture {
                        descriptor: desc.textures[i].view.descriptor.unwrap_or(0),
                    },
                    wgt::BindingType::StorageTexture { .. } => Kind::StorageImage {
                        descriptor: desc.textures[i].view.descriptor.unwrap_or(0),
                    },
                    wgt::BindingType::Sampler(_) => Kind::BoundSampler {
                        descriptor: desc.samplers[i].descriptor,
                    },
                    _ => continue,
                };
                resources.push(BoundResource {
                    binding: entry.binding,
                    array_index: k as u8,
                    kind,
                });
            }
        }
        BindGroup {
            resources: resources.into_boxed_slice(),
        }
    }

    pub(crate) fn new_sampler(&self, desc: &hal::SamplerDescriptor) -> Result<Sampler, hal::DeviceError> {
        let mut s = unsafe {
            let mut m = core::mem::MaybeUninit::<DkSampler>::uninit();
            dkSamplerDefaults(m.as_mut_ptr());
            m.assume_init()
        };
        let filter = |f: wgt::FilterMode| match f {
            wgt::FilterMode::Nearest => DkFilter::DkFilter_Nearest,
            wgt::FilterMode::Linear => DkFilter::DkFilter_Linear,
        };
        s.minFilter = filter(desc.min_filter);
        s.magFilter = filter(desc.mag_filter);
        s.mipFilter = match desc.mipmap_filter {
            wgt::MipmapFilterMode::Nearest => DkMipFilter::DkMipFilter_Nearest,
            wgt::MipmapFilterMode::Linear => DkMipFilter::DkMipFilter_Linear,
        };
        for (d, m) in s.wrapMode.iter_mut().zip(desc.address_modes) {
            *d = match m {
                wgt::AddressMode::ClampToEdge => DkWrapMode::DkWrapMode_ClampToEdge,
                wgt::AddressMode::Repeat => DkWrapMode::DkWrapMode_Repeat,
                wgt::AddressMode::MirrorRepeat => DkWrapMode::DkWrapMode_MirroredRepeat,
                wgt::AddressMode::ClampToBorder => DkWrapMode::DkWrapMode_ClampToBorder,
            };
        }
        s.lodClampMin = desc.lod_clamp.start;
        s.lodClampMax = desc.lod_clamp.end;
        if let Some(c) = desc.compare {
            s.compareEnable = true;
            s.compareOp = compare_op(c);
        }
        s.maxAnisotropy = desc.anisotropy_clamp.max(1) as f32;
        let border = match desc.border_color {
            Some(wgt::SamplerBorderColor::OpaqueBlack) => [0.0, 0.0, 0.0, 1.0],
            Some(wgt::SamplerBorderColor::OpaqueWhite) => [1.0; 4],
            _ => [0.0; 4],
        };
        for (d, v) in s.borderColor.iter_mut().zip(border) {
            d.value_f = v;
        }
        let descriptor = self
            .shared
            .descriptors
            .lock()
            .new_sampler(&s)
            .ok_or(hal::DeviceError::OutOfMemory)?;
        Ok(Sampler { descriptor })
    }
}
