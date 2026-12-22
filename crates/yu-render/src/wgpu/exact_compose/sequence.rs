use crate::wgpu::device::GpuContext;
use crate::wgpu::exact_compose::BindGroupKey;
use crate::wgpu::exact_compose::EXACT_UNIFORM_STRIDE;
use crate::wgpu::exact_compose::ExactComposer;
use crate::wgpu::exact_compose::ExactDrawCall;
use crate::wgpu::exact_compose::ExactGpuParams;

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
