use std::collections::BTreeMap;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::shaders::exact_compose_wgsl;

const EXACT_UNIFORM_STRIDE: u64 = 256;
const EXACT_UNIFORM_CAPACITY: u64 = 256 * 1024;
const MAX_CACHED_BIND_GROUPS: usize = 256;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ExactGpuParams {
    pub dst_w: u32,
    pub dst_h: u32,
    pub src_tex_w: u32,
    pub src_tex_h: u32,
    pub mask_tex_w: u32,
    pub mask_tex_h: u32,
    pub clip_x0: i32,
    pub clip_y0: i32,
    pub clip_w: u32,
    pub clip_h: u32,
    pub layer_a: i32,
    pub mode_code: u32,
    pub flags: u32,
    pub t: i32,
    pub ta: i32,
    pub pad0: u32,
    pub left: f32,
    pub top: f32,
    pub dest_w: f32,
    pub dest_h: f32,
    pub uv0: f32,
    pub uv1: f32,
    pub uv2: f32,
    pub uv3: f32,
}

struct CachedBindGroup {
    group: wgpu::BindGroup,
    last_use: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct BindGroupKey {
    dst_id: u64,
    scratch_id: u64,
    src_id: u64,
    mask_id: u64,
}

struct ScratchTex {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
    id: u64,
}

pub(crate) struct ExactComposer {
    device: wgpu::Device,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
    uniform_buf: wgpu::Buffer,
    uniform_cap: u64,
    tbl_views: Vec<wgpu::TextureView>,
    dummy_mask_view: wgpu::TextureView,
    scratch: std::cell::RefCell<Option<ScratchTex>>,
    next_scratch_id: std::cell::Cell<u64>,
    bind_groups: std::cell::RefCell<BTreeMap<BindGroupKey, CachedBindGroup>>,
    uniform_used: std::cell::Cell<u64>,
    clock: std::cell::Cell<u64>,
}

impl ExactComposer {
    pub(crate) fn new(ctx: &GpuContext) -> Result<Self, Diag> {
        let layout = crate::wgpu::layout_entries::create_layout(
            &ctx.device,
            "yu-backend-wgpu exact composite layout",
            &crate::wgpu::layout_entries::exact_composite_entries(),
        );
        let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu exact composite pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        let scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu exact compose"),
            source: wgpu::ShaderSource::Wgsl(exact_compose_wgsl().into()),
        });
        let pipeline = ctx.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("yu-backend-wgpu exact compose"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("exact_compose_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(Diag::fatal(code::TARGET, Boundary::Platform)
                .with_detail(format!("exact compose pipeline creation failed: {error}")));
        }

        let uniform_cap = ctx
            .device
            .limits()
            .max_uniform_buffer_binding_size
            .clamp(EXACT_UNIFORM_CAPACITY, 16 * 1024 * 1024);
        let uniform_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("yu-backend-wgpu exact params ring"),
            size: uniform_cap,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let raw_tables = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reverse/evidence/cpu_blend_mode_tables.bin"
        ));
        let mut tbl_views = Vec::with_capacity(4);
        for t in 0..4 {
            let mut rgba = vec![0u8; 256 * 256 * 4];
            for y in 0..256usize {
                for x in 0..256usize {
                    for c in 0..4 {
                        let mode = 3 + t * 4 + c;
                        rgba[(y * 256 + x) * 4 + c] = raw_tables[(mode - 3) * 65536 + (y << 8) + x];
                    }
                }
            }
            let tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
                texture_binding_view_dimension: None,
                label: Some("yu-backend-wgpu exact blend LUT"),
                size: wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256 * 4),
                    rows_per_image: Some(256),
                },
                wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
            );
            tbl_views.push(tex.create_view(&wgpu::TextureViewDescriptor::default()));
        }

        let dummy_mask_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some("yu-backend-wgpu exact dummy mask"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &dummy_mask_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[0, 0, 0, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let dummy_mask_view = dummy_mask_tex.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            device: ctx.device.clone(),
            layout,
            pipeline,
            uniform_buf,
            uniform_cap,
            tbl_views,
            dummy_mask_view,
            scratch: std::cell::RefCell::new(None),
            next_scratch_id: std::cell::Cell::new(0),
            bind_groups: std::cell::RefCell::new(BTreeMap::new()),
            uniform_used: std::cell::Cell::new(0),
            clock: std::cell::Cell::new(0),
        })
    }

    pub(crate) fn begin_frame(&self) {
        self.uniform_used.set(0);
        self.evict_bind_groups();
    }

    fn evict_bind_groups(&self) {
        let mut groups = self.bind_groups.borrow_mut();
        if groups.len() <= MAX_CACHED_BIND_GROUPS {
            return;
        }
        let now = self.clock.get();
        let keep = MAX_CACHED_BIND_GROUPS / 2;
        groups.retain(|_, entry| now.saturating_sub(entry.last_use) < 8);
        if groups.len() > keep {
            let mut aged: Vec<(u64, BindGroupKey)> = groups.iter().map(|(k, v)| (v.last_use, *k)).collect();
            aged.sort_unstable();
            let excess = groups.len() - keep;
            for (_, k) in aged.into_iter().take(excess) {
                groups.remove(&k);
            }
        }
    }

    pub(crate) fn ensure_sequence_scratch(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView, u64) {
        let (tex, view, id) = self.ensure_scratch(ctx, width, height);
        (tex, view, id | (1u64 << 63))
    }

    fn ensure_scratch(&self, ctx: &GpuContext, width: u32, height: u32) -> (wgpu::Texture, wgpu::TextureView, u64) {
        {
            let guard = self.scratch.borrow();
            if let Some(s) = guard.as_ref()
                && s.width >= width
                && s.height >= height
            {
                return (s.tex.clone(), s.view.clone(), s.id);
            }
        }
        let tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some("yu-backend-wgpu exact compose scratch"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let id = self.next_scratch_id.get().wrapping_add(1);
        self.next_scratch_id.set(id);
        *self.scratch.borrow_mut() = Some(ScratchTex {
            tex: tex.clone(),
            view: view.clone(),
            width,
            height,
            id,
        });
        (tex, view, id)
    }

    fn get_bind_group(&self, key: BindGroupKey, views: [&wgpu::TextureView; 4]) -> wgpu::BindGroup {
        let now = self.clock.get();
        if let Some(entry) = self.bind_groups.borrow_mut().get_mut(&key) {
            entry.last_use = now;
            return entry.group.clone();
        }
        let [scratch_view, src_view, mask_view, dst_view] = views;
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yu-backend-wgpu exact composite bind group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scratch_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.uniform_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(96),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(dst_view),
                },
            ],
        });
        self.bind_groups.borrow_mut().insert(
            key,
            CachedBindGroup {
                group: group.clone(),
                last_use: now,
            },
        );
        group
    }

    pub(crate) fn encode_draw(&self, ctx: &GpuContext, encoder: &mut wgpu::CommandEncoder, call: ExactDrawCall<'_>) {
        let ExactDrawCall {
            dst_tex,
            dst_view,
            dst_key,
            src_view,
            src_key,
            mask_view,
            mask_key,
            mut params,
        } = call;
        let (dst_w, dst_h) = (dst_tex.width(), dst_tex.height());
        if params.clip_w == 0
            || params.clip_h == 0
            || params.layer_a <= 0
            || dst_w == 0
            || dst_h == 0
            || params.src_tex_w == 0
            || params.src_tex_h == 0
        {
            return;
        }
        if mask_view.is_none() {
            params.mask_tex_w = 0;
            params.mask_tex_h = 0;
        }
        let cx0 = params.clip_x0.max(0).min(dst_w as i32) as u32;
        let cx1 = (params.clip_x0 + params.clip_w as i32).clamp(0, dst_w as i32) as u32;
        let cy0 = params.clip_y0.max(0).min(dst_h as i32) as u32;
        let cy1 = (params.clip_y0 + params.clip_h as i32).clamp(0, dst_h as i32) as u32;
        if cx1 <= cx0 || cy1 <= cy0 {
            return;
        }
        params.clip_x0 = cx0 as i32;
        params.clip_w = cx1 - cx0;
        params.clip_y0 = cy0 as i32;
        params.clip_h = cy1 - cy0;

        let uniform_offset = self.uniform_used.get();
        if uniform_offset + EXACT_UNIFORM_STRIDE > self.uniform_cap {
            return;
        }
        self.uniform_used.set(uniform_offset + EXACT_UNIFORM_STRIDE);
        ctx.queue
            .write_buffer(&self.uniform_buf, uniform_offset, bytemuck::bytes_of(&params));

        self.clock.set(self.clock.get().wrapping_add(1));
        self.evict_bind_groups();

        let (scratch_tex, scratch_view, scratch_id) = self.ensure_scratch(ctx, dst_w, dst_h);
        let has_mask = mask_view.is_some();
        let mask_view_ref = mask_view.unwrap_or(&self.dummy_mask_view);
        let key = BindGroupKey {
            dst_id: scratch_id | (1u64 << 63),
            scratch_id: dst_key,
            src_id: src_key,
            mask_id: if has_mask { mask_key } else { 0 },
        };
        let bg = self.get_bind_group(key, [&scratch_view, src_view, mask_view_ref, dst_view]);

        let seg_workgroups = params.clip_w.div_ceil(8).div_ceil(64).max(1);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("yu-backend-wgpu exact compose pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bg, &[uniform_offset as u32]);
            pass.dispatch_workgroups(seg_workgroups, params.clip_h, 1);
        }

        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &scratch_tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: params.clip_x0 as u32,
                    y: params.clip_y0 as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: dst_tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: params.clip_x0 as u32,
                    y: params.clip_y0 as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: params.clip_w,
                height: params.clip_h,
                depth_or_array_layers: 1,
            },
        );
    }
}

pub(crate) struct ExactSequenceSurface<'a> {
    pub tex: &'a wgpu::Texture,
    pub view: &'a wgpu::TextureView,
    pub key: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct ExactBatchItem {
    pub params: ExactGpuParams,
    pub src_key: u64,
    pub src_view: wgpu::TextureView,
    pub mask_key: u64,
    pub mask_view: Option<wgpu::TextureView>,
}

pub(crate) fn exact_gpu_params(
    dst_w: u32,
    dst_h: u32,
    exact: &crate::wgpu::passes::ExactDrawParams,
    mask_view: Option<&wgpu::TextureView>,
) -> ExactGpuParams {
    let mask_active = mask_view.is_some();
    let (mask_w, mask_h) = if mask_active { exact.mask_size } else { (0, 0) };

    let mut flags = 0u32;
    if exact.pixel_alpha {
        flags |= 1;
    }
    if mask_active {
        flags |= 2;
    }
    if exact.draw_w < 0.0 {
        flags |= 4;
    }
    if exact.draw_h < 0.0 {
        flags |= 8;
    }
    if exact.linear_filter {
        flags |= 16;
    }
    if exact.mask_flags & 1 != 0 {
        flags |= 32;
    }
    if exact.mask_flags & 2 != 0 {
        flags |= 64;
    }
    if exact.mask_flags & 4 != 0 {
        flags |= 128;
    }
    let left = if exact.draw_w < 0.0 {
        exact.x + exact.draw_w
    } else {
        exact.x
    };
    let top = if exact.draw_h < 0.0 {
        exact.y + exact.draw_h
    } else {
        exact.y
    };
    let integral = left.fract() == 0.0
        && top.fract() == 0.0
        && exact.draw_w.abs().fract() == 0.0
        && exact.draw_h.abs().fract() == 0.0;
    if integral {
        flags |= 512;
    }
    ExactGpuParams {
        dst_w,
        dst_h,
        src_tex_w: exact.src_size.0,
        src_tex_h: exact.src_size.1,
        mask_tex_w: mask_w,
        mask_tex_h: mask_h,
        clip_x0: exact.clip_x0,
        clip_y0: exact.clip_y0,
        clip_w: exact.clip_w,
        clip_h: exact.clip_h,
        layer_a: i32::from(exact.layer_a),
        mode_code: u32::from(exact.mode_code),
        flags,
        t: exact.t,
        ta: exact.ta,
        pad0: 0,
        left: exact.x as f32,
        top: exact.y as f32,
        dest_w: exact.draw_w as f32,
        dest_h: exact.draw_h as f32,
        uv0: exact.uv[0],
        uv1: exact.uv[1],
        uv2: exact.uv[2],
        uv3: exact.uv[3],
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SeqRect {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

impl SeqRect {
    fn area(&self) -> u64 {
        u64::from(self.x1.saturating_sub(self.x0)) * u64::from(self.y1.saturating_sub(self.y0))
    }

    fn minus_into(&self, hole: SeqRect, out: &mut Vec<SeqRect>) {
        let ix0 = self.x0.max(hole.x0);
        let iy0 = self.y0.max(hole.y0);
        let ix1 = self.x1.min(hole.x1);
        let iy1 = self.y1.min(hole.y1);
        if ix1 <= ix0 || iy1 <= iy0 {
            out.push(*self);
            return;
        }
        if self.y0 < iy0 {
            out.push(SeqRect {
                x0: self.x0,
                x1: self.x1,
                y0: self.y0,
                y1: iy0,
            });
        }
        if iy1 < self.y1 {
            out.push(SeqRect {
                x0: self.x0,
                x1: self.x1,
                y0: iy1,
                y1: self.y1,
            });
        }
        if self.x0 < ix0 {
            out.push(SeqRect {
                x0: self.x0,
                x1: ix0,
                y0: iy0,
                y1: iy1,
            });
        }
        if ix1 < self.x1 {
            out.push(SeqRect {
                x0: ix1,
                x1: self.x1,
                y0: iy0,
                y1: iy1,
            });
        }
    }
}

fn seq_diff(rect: SeqRect, covered: &[SeqRect]) -> Vec<SeqRect> {
    if covered.is_empty() {
        return vec![rect];
    }
    let mut pieces = vec![rect];
    let mut spare: Vec<SeqRect> = Vec::new();
    for c in covered {
        spare.clear();
        for p in &pieces {
            p.minus_into(*c, &mut spare);
        }
        std::mem::swap(&mut pieces, &mut spare);
    }
    pieces
}

fn seq_valid_after_write(prev_valid_on_out: &[SeqRect], written: SeqRect) -> Vec<SeqRect> {
    let mut out = Vec::with_capacity(prev_valid_on_out.len() * 4 + 1);
    for r in prev_valid_on_out {
        r.minus_into(written, &mut out);
    }
    out.push(written);
    out
}

fn clear_batch_texture(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, color: wgpu::Color) {
    let attachments = [Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(color),
            store: wgpu::StoreOp::Store,
        },
    })];
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        multiview_mask: None,
        label: Some("yu-backend-wgpu exact sequence clear"),
        color_attachments: &attachments,
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    }));
}

impl ExactComposer {
    pub(crate) fn encode_sequence(
        &self,
        ctx: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &ExactSequenceSurface<'_>,
        scratch: &ExactSequenceSurface<'_>,
        clear: Option<wgpu::Color>,
        items: &[ExactBatchItem],
    ) -> (u64, u64, u64) {
        let dst_w = target.tex.width();
        let dst_h = target.tex.height();
        if dst_w == 0 || dst_h == 0 {
            return (0, 0, 0);
        }

        let mut draws: Vec<(ExactGpuParams, SeqRect, &ExactBatchItem)> = Vec::with_capacity(items.len());
        for item in items {
            let mut params = item.params;
            if item.mask_view.is_none() {
                params.mask_tex_w = 0;
                params.mask_tex_h = 0;
            }
            let cx0 = params.clip_x0.max(0).min(dst_w as i32) as u32;
            let cx1 = (i64::from(params.clip_x0) + i64::from(params.clip_w)).clamp(0, i64::from(dst_w)) as u32;
            let cy0 = params.clip_y0.max(0).min(dst_h as i32) as u32;
            let cy1 = (i64::from(params.clip_y0) + i64::from(params.clip_h)).clamp(0, i64::from(dst_h)) as u32;
            if cx1 <= cx0 || cy1 <= cy0 || params.layer_a <= 0 || params.src_tex_w == 0 || params.src_tex_h == 0 {
                continue;
            }
            params.clip_x0 = cx0 as i32;
            params.clip_w = cx1 - cx0;
            params.clip_y0 = cy0 as i32;
            params.clip_h = cy1 - cy0;
            draws.push((
                params,
                SeqRect {
                    x0: cx0,
                    y0: cy0,
                    x1: cx1,
                    y1: cy1,
                },
                item,
            ));
        }

        if draws.is_empty() {
            if let Some(color) = clear {
                clear_batch_texture(encoder, target.view, color);
            }
            return (0, 0, 0);
        }

        self.clock.set(self.clock.get().wrapping_add(1));
        self.evict_bind_groups();

        if let Some(color) = clear {
            clear_batch_texture(encoder, target.view, color);
        }

        let full = SeqRect {
            x0: 0,
            y0: 0,
            x1: dst_w,
            y1: dst_h,
        };
        let max_chunk =
            ((self.uniform_cap.saturating_sub(self.uniform_used.get())) / EXACT_UNIFORM_STRIDE).max(1) as usize;

        let copy_rect =
            |encoder: &mut wgpu::CommandEncoder, src: &wgpu::Texture, dst: &wgpu::Texture, r: SeqRect| -> (u64, u64) {
                let w = r.x1.saturating_sub(r.x0);
                let h = r.y1.saturating_sub(r.y0);
                if w == 0 || h == 0 {
                    return (0, 0);
                }
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: src,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: r.x0, y: r.y0, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: dst,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: r.x0, y: r.y0, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                (1, u64::from(w) * u64::from(h) * 4)
            };

        enum Planned {
            Run {
                entries: Vec<(usize, bool, Vec<SeqRect>)>,
            },
            Single {
                index: usize,
                flush_to_target: Vec<SeqRect>,
            },
        }

        let mut valid_t = vec![full];
        let mut valid_s: Vec<SeqRect> = Vec::new();
        let mut plan: Vec<Planned> = Vec::new();

        for (index, (_, clip_ref, item)) in draws.iter().enumerate() {
            let clip = *clip_ref;
            let haz_out_target = item.src_view.texture() == target.tex
                || item.mask_view.as_ref().is_some_and(|mv| mv.texture() == target.tex);
            let haz_out_scratch = item.src_view.texture() == scratch.tex
                || item.mask_view.as_ref().is_some_and(|mv| mv.texture() == scratch.tex);

            if haz_out_target && haz_out_scratch {
                plan.push(Planned::Single {
                    index,
                    flush_to_target: seq_diff(full, &valid_t),
                });
                valid_t = vec![full];
                valid_s.clear();
                continue;
            }

            let mut chosen: Option<(u64, bool, Vec<SeqRect>)> = None;
            for read_scratch in [true, false] {
                if if read_scratch { haz_out_target } else { haz_out_scratch } {
                    continue;
                }
                let in_valid = if read_scratch { &valid_s } else { &valid_t };
                let missing = seq_diff(clip, in_valid);
                let cost = missing.iter().map(SeqRect::area).sum::<u64>();
                if chosen.as_ref().is_none_or(|c| cost < c.0) {
                    chosen = Some((cost, read_scratch, missing));
                }
            }

            let Some((_, read_scratch, copies)) = chosen else {
                plan.push(Planned::Single {
                    index,
                    flush_to_target: seq_diff(full, &valid_t),
                });
                valid_t = vec![full];
                valid_s.clear();
                continue;
            };

            let (in_valid, out_valid) = if read_scratch {
                (&valid_s, &valid_t)
            } else {
                (&valid_t, &valid_s)
            };
            let mut next_in_valid = Vec::with_capacity(in_valid.len() * 4);
            for r in in_valid {
                r.minus_into(clip, &mut next_in_valid);
            }
            let next_out_valid = seq_valid_after_write(out_valid, clip);
            if read_scratch {
                valid_t = next_out_valid;
                valid_s = next_in_valid;
            } else {
                valid_t = next_in_valid;
                valid_s = next_out_valid;
            }

            let can_join_last =
                copies.is_empty() && matches!(plan.last(), Some(Planned::Run { entries }) if entries.len() < max_chunk);
            if can_join_last {
                if let Some(Planned::Run { entries }) = plan.last_mut() {
                    entries.push((index, read_scratch, copies));
                }
            } else {
                plan.push(Planned::Run {
                    entries: vec![(index, read_scratch, copies)],
                });
            }
        }

        let tail_to_target = seq_diff(full, &valid_t);

        let mut draw_calls = 0u64;
        let mut copy_calls = 0u64;
        let mut copy_bytes = 0u64;

        for step in plan {
            match step {
                Planned::Single { index, flush_to_target } => {
                    for r in flush_to_target {
                        let (c, b) = copy_rect(encoder, scratch.tex, target.tex, r);
                        copy_calls += c;
                        copy_bytes += b;
                    }
                    let (params, _, item) = draws[index];
                    self.encode_draw(
                        ctx,
                        encoder,
                        ExactDrawCall {
                            dst_tex: target.tex,
                            dst_view: target.view,
                            dst_key: target.key,
                            src_view: &item.src_view,
                            src_key: item.src_key,
                            mask_view: item.mask_view.as_ref(),
                            mask_key: item.mask_key,
                            params,
                        },
                    );
                    draw_calls += 1;
                }
                Planned::Run { entries } => {
                    let mut i = 0usize;
                    while i < entries.len() {
                        for &r in &entries[i].2 {
                            if entries[i].1 {
                                let (c, b) = copy_rect(encoder, target.tex, scratch.tex, r);
                                copy_calls += c;
                                copy_bytes += b;
                            } else {
                                let (c, b) = copy_rect(encoder, scratch.tex, target.tex, r);
                                copy_calls += c;
                                copy_bytes += b;
                            }
                        }
                        let run_start = i;
                        i += 1;
                        while i < entries.len() && entries[i].2.is_empty() {
                            i += 1;
                        }
                        let base_offset = self.uniform_used.get();
                        let mut bytes = Vec::with_capacity((i - run_start) * EXACT_UNIFORM_STRIDE as usize);
                        for k in run_start..i {
                            let start = bytes.len();
                            bytes.extend_from_slice(bytemuck::bytes_of(&draws[entries[k].0].0));
                            bytes.resize(start + EXACT_UNIFORM_STRIDE as usize, 0);
                        }
                        ctx.queue.write_buffer(&self.uniform_buf, base_offset, &bytes);
                        self.uniform_used.set(base_offset + bytes.len() as u64);

                        {
                            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                label: Some("yu-backend-wgpu exact sequence pass"),
                                timestamp_writes: None,
                            });
                            pass.set_pipeline(&self.pipeline);
                            for k in run_start..i {
                                let params = draws[entries[k].0].0;
                                let item = draws[entries[k].0].2;
                                let (out_view, read_view, out_key, read_key) = if entries[k].1 {
                                    (target.view, scratch.view, target.key, scratch.key)
                                } else {
                                    (scratch.view, target.view, scratch.key, target.key)
                                };
                                let has_mask = item.mask_view.is_some();
                                let mask_key = if has_mask { item.mask_key } else { 0 };
                                let mask_view_ref = item.mask_view.as_ref().unwrap_or(&self.dummy_mask_view);
                                let bg_key = BindGroupKey {
                                    dst_id: out_key,
                                    scratch_id: read_key,
                                    src_id: item.src_key,
                                    mask_id: mask_key,
                                };
                                let bg =
                                    self.get_bind_group(bg_key, [out_view, &item.src_view, mask_view_ref, read_view]);
                                pass.set_bind_group(
                                    0,
                                    &bg,
                                    &[(base_offset + ((k - run_start) as u64) * EXACT_UNIFORM_STRIDE) as u32],
                                );
                                let seg_workgroups = params.clip_w.div_ceil(8).div_ceil(64).max(1);
                                pass.dispatch_workgroups(seg_workgroups, params.clip_h, 1);
                                draw_calls += 1;
                            }
                        }
                    }
                }
            }
        }

        for r in tail_to_target {
            let (c, b) = copy_rect(encoder, scratch.tex, target.tex, r);
            copy_calls += c;
            copy_bytes += b;
        }

        (draw_calls, copy_calls, copy_bytes)
    }
}

pub(crate) struct ExactDrawCall<'a> {
    pub dst_tex: &'a wgpu::Texture,
    pub dst_view: &'a wgpu::TextureView,
    pub dst_key: u64,
    pub src_view: &'a wgpu::TextureView,
    pub src_key: u64,
    pub mask_view: Option<&'a wgpu::TextureView>,
    pub mask_key: u64,
    pub params: ExactGpuParams,
}
