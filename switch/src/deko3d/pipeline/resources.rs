use std::sync::Arc;
use std::vec::Vec;

use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::Buffer;
use crate::deko3d::DK_UNIFORM_BUF_MAX_SIZE;
use crate::deko3d::Device;
use crate::deko3d::DkFilter;
use crate::deko3d::DkMipFilter;
use crate::deko3d::DkSampler;
use crate::deko3d::DkWrapMode;
use crate::deko3d::Resource;
use crate::deko3d::TextureView;
use crate::deko3d::dkSamplerDefaults;
use crate::deko3d::pipeline::BindGroup;
use crate::deko3d::pipeline::BindGroupLayout;
use crate::deko3d::pipeline::BoundResource;
use crate::deko3d::pipeline::GroupLayout;
use crate::deko3d::pipeline::Kind;
use crate::deko3d::pipeline::PipelineLayout;
use crate::deko3d::pipeline::Sampler;
use crate::deko3d::pipeline::convert::compare_op;

impl Device {
    pub(crate) fn new_bind_group_layout(&self, desc: &hal::BindGroupLayoutDescriptor) -> BindGroupLayout {
        BindGroupLayout {
            entries: Arc::from(desc.entries),
        }
    }

    pub(crate) fn new_pipeline_layout(&self, desc: &hal::PipelineLayoutDescriptor<BindGroupLayout>) -> PipelineLayout {
        let entries: Vec<Vec<wgt::BindGroupLayoutEntry>> = desc
            .bind_group_layouts
            .iter()
            .map(|bgl| bgl.map_or_default(|b| b.entries.to_vec()))
            .collect();
        let groups: Vec<GroupLayout> = entries
            .iter()
            .map(|group| GroupLayout {
                slots: yu_shader::pipeline::group_slots(Some(group)),
            })
            .collect();
        let binding_map =
            yu_shader::pipeline::layout_binding_map(entries.iter().enumerate().map(|(i, g)| (i as u32, g.as_slice())));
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
