use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::ParamKind;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::pipelines::create_group;
use crate::wgpu::pipelines::create_uniform_buffer;
use crate::wgpu::pipelines::layout::fullscreen_pipeline;
use crate::wgpu::pipelines::layout::primitive_state;

pub(crate) struct LayerMergeBindParams {
    pub src_layer_alpha: u32,
    pub dst_layer_alpha: u32,
    pub origin: (u32, u32),
    pub dx: i32,
    pub dy: i32,
}

pub(crate) struct CompositeBindParams {
    pub mode: u32,
    pub src_layer_alpha: u32,
    pub dst_layer_alpha: u32,
    pub dx: i32,
    pub dy: i32,
}

pub(crate) struct AnchorTransitionParams {
    pub tex_ids: [u64; 4],
    pub mode: u32,
    pub dx: i32,
    pub dy: i32,
    pub set: i32,
    pub set2: i32,
}

impl PipelineCache {
    pub(crate) fn ensure_layer_merge_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.layer_merge_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "merge pipeline", || {
            ctx.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu merge"),
                layout: Some(&self.layer_merge_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.layer_merge_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: primitive_state(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.layer_merge_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                cache: None,
            })
        })??;
        self.layer_merge_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub(crate) fn layer_merge_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.layer_merge_pipeline.as_ref()
    }

    pub(crate) fn ensure_composite_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.composite_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "composite pipeline", || {
            fullscreen_pipeline(
                ctx,
                "yu-backend-wgpu composite",
                &self.composite_shader,
                &self.composite_pipeline_layout,
            )
        })??;
        self.composite_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub(crate) fn composite_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.composite_pipeline.as_ref()
    }

    pub(crate) fn ensure_anchor_transition_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.anchor_transition_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "anchored transition pipeline", || {
            fullscreen_pipeline(
                ctx,
                "yu-backend-wgpu transition anchored",
                &self.anchor_transition_shader,
                &self.anchor_transition_pipeline_layout,
            )
        })??;
        self.anchor_transition_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub(crate) fn anchor_transition_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.anchor_transition_pipeline.as_ref()
    }

    pub(crate) fn create_anchor_transition_bind_group(
        &mut self,
        ctx: &GpuContext,
        base: &wgpu::TextureView,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
        mask: &wgpu::TextureView,
        params: AnchorTransitionParams,
    ) -> Result<wgpu::BindGroup, Diag> {
        let AnchorTransitionParams {
            tex_ids,
            mode,
            dx,
            dy,
            set,
            set2,
        } = params;
        let uniform = [
            mode,
            dx as u32,
            dy as u32,
            set.clamp(0, 256) as u32,
            set2.clamp(0, 256) as u32,
            0,
            0,
            0,
        ];
        let mut words = [0u32; 12];
        words[..8].copy_from_slice(&uniform);
        if let Some(hit) = self.param_groups.get(ParamKind::AnchorTransition, 0, tex_ids, words) {
            return Ok(hit);
        }
        let buffer = create_uniform_buffer(ctx, "yu-backend-wgpu transition anchored params", &uniform);
        let group = create_group(ctx, &self.anchor_transition_layout, &[base, from, to, mask], &buffer)?;
        self.param_groups
            .insert(ParamKind::AnchorTransition, 0, tex_ids, words, group.clone());
        self.total_bind_groups_created += 1;
        Ok(group)
    }

    pub(crate) fn create_composite_bind_group(
        &mut self,
        ctx: &GpuContext,
        lower: &wgpu::TextureView,
        upper: &wgpu::TextureView,
        params: CompositeBindParams,
        lower_id: u64,
        upper_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let CompositeBindParams {
            mode,
            src_layer_alpha,
            dst_layer_alpha,
            dx,
            dy,
        } = params;
        let uniform = [mode, src_layer_alpha, dst_layer_alpha, dx as u32, dy as u32, 0, 0, 0];
        let mut words = [0u32; 12];
        words[..8].copy_from_slice(&uniform);
        let ids = [lower_id, upper_id, 0, 0];
        if let Some(hit) = self.param_groups.get(ParamKind::Composite, 0, ids, words) {
            return Ok(hit);
        }
        let buffer = create_uniform_buffer(ctx, "yu-backend-wgpu composite uniform", &uniform);
        let group = create_group(ctx, &self.composite_layout, &[lower, upper], &buffer)?;
        self.param_groups
            .insert(ParamKind::Composite, 0, ids, words, group.clone());
        self.total_bind_groups_created += 1;
        Ok(group)
    }

    pub(crate) fn create_layer_merge_bind_group(
        &mut self,
        ctx: &GpuContext,
        lower: &wgpu::TextureView,
        upper: &wgpu::TextureView,
        params: LayerMergeBindParams,
        lower_id: u64,
        upper_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let LayerMergeBindParams {
            src_layer_alpha,
            dst_layer_alpha,
            origin,
            dx,
            dy,
        } = params;
        let uniform = [
            src_layer_alpha,
            dst_layer_alpha,
            dx as u32,
            dy as u32,
            origin.0,
            origin.1,
            0,
            0,
        ];
        let mut words = [0u32; 12];
        words[..8].copy_from_slice(&uniform);
        let ids = [lower_id, upper_id, 0, 0];
        if let Some(hit) = self.param_groups.get(ParamKind::LayerMerge, 0, ids, words) {
            return Ok(hit);
        }
        let buffer = create_uniform_buffer(ctx, "yu-backend-wgpu merge params", &uniform);
        let group = create_group(ctx, &self.layer_merge_layout, &[lower, upper], &buffer)?;
        self.param_groups
            .insert(ParamKind::LayerMerge, 0, ids, words, group.clone());
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}
