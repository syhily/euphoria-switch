use std::vec::Vec;

use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::Device;
use crate::deko3d::DkFace;
use crate::deko3d::DkFrontFace;
use crate::deko3d::DkPolygonFlag_All;
use crate::deko3d::DkPolygonMode;
use crate::deko3d::DkVtxAttribSize;
use crate::deko3d::DkVtxAttribType;
use crate::deko3d::Resource;
use crate::deko3d::dkBlendStateDefaults;
use crate::deko3d::dkBlendStateSetFactors;
use crate::deko3d::dkBlendStateSetOps;
use crate::deko3d::dkColorStateDefaults;
use crate::deko3d::dkColorStateSetBlendEnable;
use crate::deko3d::dkColorWriteStateDefaults;
use crate::deko3d::dkColorWriteStateSetMask;
use crate::deko3d::dkDepthStencilStateDefaults;
use crate::deko3d::dkMultisampleStateDefaults;
use crate::deko3d::dkRasterizerStateDefaults;
use crate::deko3d::ffi::DkBlendState;
use crate::deko3d::ffi::DkColorState;
use crate::deko3d::ffi::DkColorWriteState;
use crate::deko3d::ffi::DkDepthStencilState;
use crate::deko3d::ffi::DkMultisampleState;
use crate::deko3d::ffi::DkPrimitive;
use crate::deko3d::ffi::DkRasterizerState;
use crate::deko3d::ffi::DkVtxAttribState;
use crate::deko3d::ffi::DkVtxBufferState;
use crate::deko3d::pipeline::ComputePipeline;
use crate::deko3d::pipeline::PipelineLayout;
use crate::deko3d::pipeline::RenderPipeline;
use crate::deko3d::pipeline::Sampling;
use crate::deko3d::pipeline::ShaderModule;
use crate::deko3d::pipeline::convert::blend_factor;
use crate::deko3d::pipeline::convert::blend_op;
use crate::deko3d::pipeline::convert::compare_op;
use crate::deko3d::pipeline::convert::stencil_op;
use crate::deko3d::pipeline::convert::vertex_format;

impl Device {
    pub(crate) fn new_render_pipeline(
        &self,
        desc: &hal::RenderPipelineDescriptor<PipelineLayout, ShaderModule, Resource>,
    ) -> Result<RenderPipeline, hal::PipelineError> {
        let hal::VertexProcessor::Standard {
            vertex_buffers,
            vertex_stage,
        } = &desc.vertex_processor
        else {
            return Err(hal::PipelineError::EntryPoint(naga::ShaderStage::Task));
        };
        let mut sampling = Sampling::default();
        let vs_stage = self.glsl(vertex_stage, naga::ShaderStage::Vertex, desc.layout, &mut sampling)?;
        let first_instance = vs_stage.first_instance;
        let mut push_constants = vs_stage.push_constants;
        let vs = self.compile(&vs_stage, naga::ShaderStage::Vertex)?;
        let fs = match &desc.fragment_stage {
            Some(f) => {
                let fs_out = self.glsl(f, naga::ShaderStage::Fragment, desc.layout, &mut sampling)?;
                push_constants |= fs_out.push_constants;
                Some(self.compile(&fs_out, naga::ShaderStage::Fragment)?)
            }
            None => None,
        };

        let label = desc.label.unwrap_or("unlabelled");
        match &fs {
            Some(f) => {
                log::info!(
                    "deko3d: pipeline {label}: fragment {} registers, {} scratch, {} code; vertex {} registers, {} code",
                    f.cost.0,
                    f.cost.1,
                    f.cost.2,
                    vs.cost.0,
                    vs.cost.2
                )
            }
            None => log::info!(
                "deko3d: pipeline {label}: vertex {} registers, {} code",
                vs.cost.0,
                vs.cost.2
            ),
        }

        let p = &desc.primitive;
        use wgt::PrimitiveTopology as T;

        let primitive = match p.topology {
            T::PointList => DkPrimitive::DkPrimitive_Points,
            T::LineList => DkPrimitive::DkPrimitive_Lines,
            T::LineStrip => DkPrimitive::DkPrimitive_LineStrip,
            T::TriangleList => DkPrimitive::DkPrimitive_Triangles,
            T::TriangleStrip => DkPrimitive::DkPrimitive_TriangleStrip,
        };
        let mut rasterizer = unsafe { core::mem::zeroed::<DkRasterizerState>() };
        unsafe { dkRasterizerStateDefaults(&mut rasterizer) };
        rasterizer.set_cullMode(match p.cull_mode {
            None => DkFace::DkFace_None,
            Some(wgt::Face::Front) => DkFace::DkFace_Front,
            Some(wgt::Face::Back) => DkFace::DkFace_Back,
        });
        rasterizer.set_frontFace(match p.front_face {
            wgt::FrontFace::Ccw => DkFrontFace::DkFrontFace_CCW,
            wgt::FrontFace::Cw => DkFrontFace::DkFrontFace_CW,
        });
        let mode = match p.polygon_mode {
            wgt::PolygonMode::Fill => DkPolygonMode::DkPolygonMode_Fill,
            wgt::PolygonMode::Line => DkPolygonMode::DkPolygonMode_Line,
            wgt::PolygonMode::Point => DkPolygonMode::DkPolygonMode_Point,
        };
        rasterizer.set_polygonModeFront(mode);
        rasterizer.set_polygonModeBack(mode);
        rasterizer.set_depthClampEnable(p.unclipped_depth as u32);

        let mut multisample = unsafe { core::mem::zeroed::<DkMultisampleState>() };
        unsafe { dkMultisampleStateDefaults(&mut multisample) };
        multisample.set_mode(crate::deko3d::conv::ms_mode(desc.multisample.count));
        multisample.set_alphaToCoverageEnable(desc.multisample.alpha_to_coverage_enabled as u32);

        let mut color = unsafe { core::mem::zeroed::<DkColorState>() };
        unsafe { dkColorStateDefaults(&mut color) };
        let mut color_write = unsafe { core::mem::zeroed::<DkColorWriteState>() };
        unsafe { dkColorWriteStateDefaults(&mut color_write) };
        let mut blends = Vec::with_capacity(desc.color_targets.len());
        for (i, t) in desc.color_targets.iter().enumerate() {
            let mut m = unsafe { core::mem::zeroed::<DkBlendState>() };
            unsafe { dkBlendStateDefaults(&mut m) };
            let mascara = t.as_ref().map_or(0, |t| t.write_mask.bits());
            unsafe { dkColorWriteStateSetMask(&mut color_write, i as u32, mascara) };
            if let Some(b) = t.as_ref().and_then(|t| t.blend) {
                unsafe {
                    dkColorStateSetBlendEnable(&mut color, i as u32, true);
                    dkBlendStateSetOps(&mut m, blend_op(b.color.operation), blend_op(b.alpha.operation));
                    dkBlendStateSetFactors(
                        &mut m,
                        blend_factor(b.color.src_factor),
                        blend_factor(b.color.dst_factor),
                        blend_factor(b.alpha.src_factor),
                        blend_factor(b.alpha.dst_factor),
                    );
                }
            }
            blends.push(m);
        }

        let mut depth = unsafe { core::mem::zeroed::<DkDepthStencilState>() };
        unsafe { dkDepthStencilStateDefaults(&mut depth) };
        let (mut depth_bias, mut stencil) = ((0.0, 0.0, 0.0), (0xff, 0xff));
        match &desc.depth_stencil {
            Some(ds) => {
                let compare = ds.depth_compare.unwrap_or(wgt::CompareFunction::Always);
                let writes = ds.depth_write_enabled.unwrap_or(false);
                depth.set_depthTestEnable((compare != wgt::CompareFunction::Always || writes) as u32);
                depth.set_depthWriteEnable(writes as u32);
                depth.set_depthCompareOp(compare_op(compare));
                if ds.stencil.is_enabled() {
                    depth.set_stencilTestEnable(1);
                    let (f, b) = (&ds.stencil.front, &ds.stencil.back);
                    depth.set_stencilFrontFailOp(stencil_op(f.fail_op));
                    depth.set_stencilFrontPassOp(stencil_op(f.pass_op));
                    depth.set_stencilFrontDepthFailOp(stencil_op(f.depth_fail_op));
                    depth.set_stencilFrontCompareOp(compare_op(f.compare));
                    depth.set_stencilBackFailOp(stencil_op(b.fail_op));
                    depth.set_stencilBackPassOp(stencil_op(b.pass_op));
                    depth.set_stencilBackDepthFailOp(stencil_op(b.depth_fail_op));
                    depth.set_stencilBackCompareOp(compare_op(b.compare));
                    stencil = (ds.stencil.read_mask as u8, ds.stencil.write_mask as u8);
                }
                if ds.bias.is_enabled() {
                    rasterizer.set_depthBiasEnableMask(DkPolygonFlag_All);
                    depth_bias = (ds.bias.constant as f32, ds.bias.clamp, ds.bias.slope_scale);
                }
            }
            None => {
                depth.set_depthTestEnable(0);
                depth.set_depthWriteEnable(0);
            }
        }

        let mut attribs = Vec::new();
        let mut buffer_states = Vec::new();
        for (i, vb) in vertex_buffers.iter().enumerate() {
            let Some(vb) = vb else {
                buffer_states.push(DkVtxBufferState { stride: 0, divisor: 0 });
                continue;
            };
            buffer_states.push(DkVtxBufferState {
                stride: vb.array_stride as u32,
                divisor: (vb.step_mode == wgt::VertexStepMode::Instance) as u32,
            });
            for a in vb.attributes {
                let (size, kind, bgra) = vertex_format(a.format);
                let mut s = unsafe { core::mem::zeroed::<DkVtxAttribState>() };
                s.set_bufferId(i as u32);
                s.set_isFixed(0);
                s.set_offset(a.offset as u32);
                s.set_size(size);
                s.set_type(kind);
                s.set_isBgra(bgra as u32);
                let l = a.shader_location as usize;
                if attribs.len() <= l {
                    let mut fixed = unsafe { core::mem::zeroed::<DkVtxAttribState>() };
                    fixed.set_isFixed(1);
                    fixed.set_size(DkVtxAttribSize::DkVtxAttribSize_1x32);
                    fixed.set_type(DkVtxAttribType::DkVtxAttribType_Float);
                    attribs.resize(l + 1, fixed);
                }
                attribs[l] = s;
            }
        }

        Ok(RenderPipeline {
            vs,
            fs,
            sampling,
            first_instance,
            push_constants,
            primitive,
            strip: p.strip_index_format.is_some() || matches!(p.topology, T::LineStrip | T::TriangleStrip),
            rasterizer,
            multisample,

            sample_mask: (desc.multisample.mask & 0xffff) as u32,
            color,
            color_write,
            blends,
            depth,
            depth_bias,
            stencil,
            attribs,
            vertex_buffers: buffer_states,
        })
    }

    pub(crate) fn new_compute_pipeline(
        &self,
        desc: &hal::ComputePipelineDescriptor<PipelineLayout, ShaderModule, Resource>,
    ) -> Result<ComputePipeline, hal::PipelineError> {
        let mut sampling = Sampling::default();
        let g = self.glsl(&desc.stage, naga::ShaderStage::Compute, desc.layout, &mut sampling)?;
        Ok(ComputePipeline {
            push_constants: g.push_constants,
            cs: self.compile(&g, naga::ShaderStage::Compute)?,
            sampling,
        })
    }
}
