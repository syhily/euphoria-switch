use std::collections::BTreeMap;

use naga::ShaderStage;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_shader::plan;
use yu_shader::plan::Program;
use yu_shader::plan::ProgramSpec;
use yu_shader::plan::StageVariant;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::PIPELINE;
use crate::wgpu::device::ProgramModules;
use crate::wgpu::pipelines::BoundedGroupCache;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::MAX_PARAM_GROUPS;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::pipelines::texture_groups::MAX_PAINT_GROUPS;

impl PipelineCache {
    pub fn new(ctx: &GpuContext) -> Result<Self, Diag> {
        let programs = plan::programs()
            .iter()
            .filter(|spec| !matches!(spec.program, Program::Present | Program::ExactCompose))
            .map(|spec| (spec.program, ProgramResources::build(ctx, spec)))
            .collect();
        let samplers = [
            make_sampler(ctx, FilterKind::Point),
            make_sampler(ctx, FilterKind::Linear),
        ];
        Ok(Self {
            programs,
            samplers,
            renders: BTreeMap::new(),
            precompiled_disabled: false,
            tint_bind_groups: BTreeMap::new(),
            bind_groups: BoundedGroupCache::new(4096),
            param_groups: BoundedGroupCache::new(MAX_PARAM_GROUPS),
            texture_refs: rustc_hash::FxHashMap::default(),
            paint_groups: BoundedGroupCache::new(MAX_PAINT_GROUPS),
            total_pipelines_created: 0,
            total_bind_groups_created: 0,
        })
    }

    pub(crate) fn prewarm(&mut self, ctx: &GpuContext) {
        let mut failures: Vec<String> = Vec::new();
        for key in Self::warm_keys() {
            if let Err(error) = self.ensure_render(ctx, key) {
                failures.push(format!("{}: {error}", key.label()));
            }
        }
        if !failures.is_empty() {
            let detail = format!(
                "pipeline prewarm failed for {} pipeline(s):\n{}",
                failures.len(),
                failures.join("\n")
            );
            log::error!(target: "yu-render", "[pipeline] {detail}");
            if let Some(error_file) = &ctx.error_file
                && let Some(parent) = error_file.parent()
            {
                let _ = std::fs::create_dir_all(parent);
                let _ = std::fs::write(error_file, &detail);
            }
        }
    }

    fn warm_keys() -> Vec<RenderKey> {
        let mut keys = vec![
            RenderKey::ConstantBlend,
            RenderKey::Paint { alpha_only: false },
            RenderKey::Paint { alpha_only: true },
            RenderKey::Program(Program::Lerp),
            RenderKey::Program(Program::Merge),
            RenderKey::Program(Program::Composite),
            RenderKey::Program(Program::Transition),
            RenderKey::Program(Program::Transform),
            RenderKey::Program(Program::Resample),
            RenderKey::Program(Program::Size4),
            RenderKey::Program(Program::Rotate),
        ];
        keys.extend(Self::glyph_keys());
        for mode in BlendMode::ALL {
            for pixel_alpha in [false, true] {
                keys.push(RenderKey::Quad(mode, pixel_alpha));
            }
        }
        keys
    }

    fn glyph_keys() -> [RenderKey; 4] {
        [
            RenderKey::Glyph {
                over: true,
                mask: false,
            },
            RenderKey::Glyph {
                over: false,
                mask: false,
            },
            RenderKey::Glyph { over: true, mask: true },
            RenderKey::Glyph {
                over: false,
                mask: true,
            },
        ]
    }

    pub(crate) fn ensure_glyph_pipelines(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        for key in Self::glyph_keys() {
            self.ensure_render(ctx, key)?;
        }
        Ok(())
    }

    pub(crate) fn ensure_render(&mut self, ctx: &GpuContext, key: RenderKey) -> Result<(), Diag> {
        let key = key.canonical();
        if self.renders.contains_key(&key) {
            return Ok(());
        }
        let pipeline = self.build_render(ctx, key)?;
        self.renders.insert(key, pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    fn build_render(&mut self, ctx: &GpuContext, key: RenderKey) -> Result<wgpu::RenderPipeline, Diag> {
        let program = key.program();
        let src_mode = key.src_mode();
        let stage = |stage: ShaderStage| {
            plan::render_stage(program, stage, src_mode).ok_or_else(|| {
                Diag::fatal(PIPELINE, Boundary::Platform)
                    .with_detail(format!("{} has no planned {stage:?} stage", key.label()))
            })
        };
        let vertex = stage(ShaderStage::Vertex)?;
        let fragment = stage(ShaderStage::Fragment)?;
        let vertex_buffers = vertex_buffers();
        let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = if plan::program_spec(program).vertex_buffers {
            &vertex_buffers
        } else {
            &[]
        };
        let label = key.label();
        let targets = [Some(wgpu::ColorTargetState {
            format: TARGET_FORMAT,
            blend: key.blend(),
            write_mask: key.write_mask(),
        })];
        let resources = self.resources(program)?;
        let layout = resources.layout.clone();
        let base = resources.modules.base.clone();
        let precompiled = (!self.precompiled_disabled)
            .then(|| {
                resources
                    .modules
                    .precompiled(vertex)
                    .cloned()
                    .zip(resources.modules.precompiled(fragment).cloned())
            })
            .flatten();
        let descriptor = |vertex_module, fragment_module| {
            render_descriptor(
                &label,
                &layout,
                buffers,
                &targets,
                (vertex_module, vertex),
                (fragment_module, fragment),
            )
        };
        let Some((vertex_module, fragment_module)) = precompiled else {
            return ctx.create_render_pipeline(&descriptor(&base, &base));
        };
        match ctx.create_render_pipeline(&descriptor(&vertex_module, &fragment_module)) {
            Ok(pipeline) => Ok(pipeline),
            Err(first) => {
                if !ctx.is_precompiled_only() {
                    self.precompiled_disabled = true;
                }
                ctx.retry_without_precompiled(&label, first, || {
                    ctx.create_render_pipeline_fallback(&descriptor(&base, &base))
                })
            }
        }
    }
}

fn render_descriptor<'a>(
    label: &'a str,
    layout: &'a wgpu::PipelineLayout,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    targets: &'a [Option<wgpu::ColorTargetState>],
    vertex: (&'a wgpu::ShaderModule, &'static StageVariant),
    fragment: (&'a wgpu::ShaderModule, &'static StageVariant),
) -> wgpu::RenderPipelineDescriptor<'a> {
    let options = |variant: &'static StageVariant| wgpu::PipelineCompilationOptions {
        constants: variant.constants,
        ..Default::default()
    };
    wgpu::RenderPipelineDescriptor {
        multiview_mask: None,
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: vertex.0,
            entry_point: Some(vertex.1.entry),
            compilation_options: options(vertex.1),
            buffers,
        },
        primitive: primitive_state(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: fragment.0,
            entry_point: Some(fragment.1.entry),
            compilation_options: options(fragment.1),
            targets,
        }),
        cache: None,
    }
}

pub(super) fn vertex_buffers() -> [Option<wgpu::VertexBufferLayout<'static>>; 1] {
    [Some(wgpu::VertexBufferLayout {
        array_stride: yu_shader::layouts::VERTEX_STRIDE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &yu_shader::layouts::VERTEX_ATTRIBUTES,
    })]
}

pub(super) fn primitive_state() -> wgpu::PrimitiveState {
    wgpu::PrimitiveState {
        topology: wgpu::PrimitiveTopology::TriangleList,
        strip_index_format: None,
        front_face: wgpu::FrontFace::Ccw,
        cull_mode: None,
        unclipped_depth: false,
        polygon_mode: wgpu::PolygonMode::Fill,
        conservative: false,
    }
}

pub(super) fn make_sampler(ctx: &GpuContext, kind: FilterKind) -> wgpu::Sampler {
    let filter = match kind {
        FilterKind::Point => wgpu::FilterMode::Nearest,
        FilterKind::Linear => wgpu::FilterMode::Linear,
    };
    ctx.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("yu-backend-wgpu sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        lod_min_clamp: 0.0,
        lod_max_clamp: 0.0,
        compare: None,
        anisotropy_clamp: 1,
        border_color: None,
    })
}

pub(super) struct ProgramResources {
    pub modules: ProgramModules,
    pub group_layouts: Vec<wgpu::BindGroupLayout>,
    pub layout: wgpu::PipelineLayout,
}

impl ProgramResources {
    pub(super) fn build(ctx: &GpuContext, spec: &ProgramSpec) -> Self {
        let name = format!("yu-backend-wgpu {}", spec.name);
        let modules = ctx.create_program_shader_module(spec.program);
        let group_layouts: Vec<wgpu::BindGroupLayout> = (spec.groups)()
            .into_iter()
            .enumerate()
            .map(|(index, entries)| {
                ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some(&format!("{name} bind group {index}")),
                    entries: &entries,
                })
            })
            .collect();
        let bind_group_layouts: Vec<Option<&wgpu::BindGroupLayout>> = group_layouts.iter().map(Some).collect();
        let layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(&format!("{name} pipeline layout")),
            bind_group_layouts: &bind_group_layouts,
            immediate_size: 0,
        });
        Self {
            modules,
            group_layouts,
            layout,
        }
    }
}
