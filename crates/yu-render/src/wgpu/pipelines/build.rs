use std::collections::BTreeMap;

use naga::ShaderStage;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_shader::plan;
use yu_shader::plan::Program;
use yu_shader::plan::StageVariant;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::BoundedGroupCache;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::ParamGroupCache;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::pipelines::layout::make_sampler;
use crate::wgpu::pipelines::layout::primitive_state;
use crate::wgpu::pipelines::layout::vertex_buffers;
use crate::wgpu::pipelines::paint::MAX_PAINT_GROUPS;
use crate::wgpu::pipelines::program::ProgramResources;
use crate::wgpu::pipelines::scale::MAX_SCALE_GROUPS;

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
            tint_bind_groups: BTreeMap::new(),
            bind_groups: BoundedGroupCache::new(4096),
            param_groups: ParamGroupCache::default(),
            scale_groups: BoundedGroupCache::new(MAX_SCALE_GROUPS),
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
            RenderKey::Program(Program::ScalePsB),
            RenderKey::Program(Program::ScalePsA),
            RenderKey::Program(Program::Lerp),
            RenderKey::Program(Program::Merge),
            RenderKey::Program(Program::Composite),
            RenderKey::Program(Program::Transition),
            RenderKey::Program(Program::Transform),
            RenderKey::Program(Program::Resample),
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

    fn build_render(&self, ctx: &GpuContext, key: RenderKey) -> Result<wgpu::RenderPipeline, Diag> {
        let resources = self.resources(key.program())?;
        let program = key.program();
        let src_mode = key.src_mode();
        let stage = |stage: ShaderStage| {
            plan::render_stage(program, stage, src_mode).ok_or_else(|| {
                Diag::fatal(code::TARGET, Boundary::Platform)
                    .with_detail(format!("{} has no planned {stage:?} stage", key.label()))
            })
        };
        let vertex = stage(ShaderStage::Vertex)?;
        let fragment = stage(ShaderStage::Fragment)?;
        let options = |variant: &'static StageVariant| wgpu::PipelineCompilationOptions {
            constants: variant.constants,
            ..Default::default()
        };
        let vertex_buffers = vertex_buffers();
        let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = if plan::program_spec(program).vertex_buffers {
            &vertex_buffers
        } else {
            &[]
        };
        let label = key.label();
        ctx.checked(code::TARGET, &label, || {
            ctx.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                multiview_mask: None,
                label: Some(&label),
                layout: Some(&resources.layout),
                vertex: wgpu::VertexState {
                    module: &resources.shader,
                    entry_point: Some(vertex.entry),
                    compilation_options: options(vertex),
                    buffers,
                },
                primitive: primitive_state(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &resources.shader,
                    entry_point: Some(fragment.entry),
                    compilation_options: options(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: key.blend(),
                        write_mask: key.write_mask(),
                    })],
                }),
                cache: None,
            })
        })?
    }
}
