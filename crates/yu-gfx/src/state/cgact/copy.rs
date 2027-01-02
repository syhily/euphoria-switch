use std::rc::Rc;

use crate::HoldKind;
use crate::error;
use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::CopyKind;
use crate::op::CopyRegion;
use crate::state::FrozenVersion;
use crate::state::GfxState;
use crate::state::cg::snapshot_region_display;
use crate::state::copy_attributes;
use crate::state::resident::copy_op;
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;

#[derive(Clone, Debug)]
pub struct CopyOffsetPair {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,
}

pub(crate) enum CopyRequest<'a> {
    Kind(CopyKind),
    Retry(&'a crate::state::deferred::DeferredCopy),
}

impl GfxState {
    pub(crate) fn copy_target_is_clear(&self, dest: &LayerId) -> bool {
        if self
            .layer_fill(dest)
            .is_some_and(|fill| fill.rgba == [0; 4] && (fill.covered == fill.canvas || fill.padding == [0; 4]))
        {
            return true;
        }
        self.layer_surface(dest)
            .is_some_and(|surface| surface.to_texture().rgba.chunks_exact(4).all(|px| px == [0; 4]))
    }

    pub fn cgact_copy(&mut self, kind: CopyKind, source: &LayerId, dest: &LayerId, params: CopyOffsetPair) {
        self.cgact_copy_inner(CopyRequest::Kind(kind), source, dest, params);
    }

    pub(crate) fn cgact_copy_inner(
        &mut self,
        request: CopyRequest<'_>,
        source: &LayerId,
        dest: &LayerId,
        params: CopyOffsetPair,
    ) -> bool {
        let CopyOffsetPair { x, y, x2, y2 } = params;
        let kind = match &request {
            CopyRequest::Kind(kind) => *kind,
            CopyRequest::Retry(deferred) => deferred.kind,
        };
        if let Some(node) = self.tree.nodes.get(source) {
            let flag = self.layer_pixel_alpha(&node.layer);
            if flag {
                let layer = Rc::make_mut(&mut self.tree.nodes.get_mut(source).expect("source node").layer);
                layer.alpha_aware = true;
            }
        }
        let source_missing = !self.tree.nodes.contains_key(source);
        let source_is_group = self.tree.nodes.get(source).is_some_and(|n| n.layer.is_group());
        if matches!(request, CopyRequest::Kind(_)) {
            self.record_copy_source(source, source_missing, source_is_group);
        }
        let blank_if_source_missing = kind == CopyKind::Copy2
            && !source_is_group
            && source != dest
            && x.is_none()
            && y.is_none()
            && x2.is_none()
            && y2.is_none()
            && self.copy_target_is_clear(dest);
        if source_missing {
            if !blank_if_source_missing {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("copy source `{}` does not exist", source.display()),
                    ),
                );
                return true;
            }

            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::LAYER_MISSING,
                    format!(
                        "copy source `{}` does not exist: keeping the cleared target's transparent result",
                        source.display()
                    ),
                ),
            );
        }

        let texture_copy = matches!(kind, CopyKind::TexCopy);
        let region = if x.is_some() || y.is_some() || x2.is_some() || y2.is_some() {
            CopyRegion::Partial {
                x: x.map(|v| v.round() as i64),
                y: y.map(|v| v.round() as i64),
                x2: x2.map(|v| v.round() as i64),
                y2: y2.map(|v| v.round() as i64),
            }
        } else {
            CopyRegion::Full
        };
        if !self.tree.nodes.contains_key(dest) && !self.create_cgact_target(dest, TextureRef::None, None) {
            return true;
        }
        if self.tree.nodes.get(dest).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    "copy target is a layer group: copy-to-composite-texture semantics are not evidenced",
                ),
            );
            return true;
        }

        if !source_missing && self.surfaces.has_deferred_ops(source) {
            if let CopyRequest::Kind(_) = request {
                self.surfaces
                    .defer_copy(kind, source, dest, CopyOffsetPair { x, y, x2, y2 });
                self.copy_deferred_attributes(kind, source, dest);
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::COPY_SOURCE_GONE,
                        format!(
                            "copy source `{}` is queued behind a pending op; the copy waits for it to run",
                            source.display()
                        ),
                    ),
                );
            }
            return false;
        }
        let mut frame_source = None;
        let mut cpu_refusal = None;
        let frozen = if texture_copy || source_missing {
            None
        } else if source_is_group {
            self.retry_deferred_ops();
            if self.subtree_has_deferred_ops(source) {
                if let CopyRequest::Kind(_) = request {
                    self.surfaces
                        .defer_copy(kind, source, dest, CopyOffsetPair { x, y, x2, y2 });
                    self.copy_deferred_attributes(kind, source, dest);
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::COPY_SOURCE_GONE,
                            format!(
                                "copy source `{}` has a child queued behind a pending op; the copy waits for the next tick",
                                source.display()
                            ),
                        ),
                    );
                }
                return false;
            }
            frame_source = self.freeze_frame(source).ok();
            match self.freeze_composite(source, CopyRegion::Full) {
                Ok(frozen) => Some(frozen),
                Err(refusal) => {
                    cpu_refusal = Some(refusal);
                    None
                }
            }
        } else {
            let sheet = if region.is_glyph_cell()
                && !self.tree.nodes.get(dest).is_some_and(|n| n.layer.is_group())
                && !self.surface_has_pending_draws(source)
            {
                self.freeze_glyph_input(source, region).ok().flatten()
            } else {
                None
            };
            let upper = sheet
                .or_else(|| self.layer_surface(source))
                .or_else(|| self.layer_surface_without_text(source));
            if upper.is_none() {
                if let CopyRequest::Kind(_) = request {
                    self.surfaces
                        .defer_copy(kind, source, dest, CopyOffsetPair { x, y, x2, y2 });
                    self.copy_deferred_attributes(kind, source, dest);
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::COPY_SOURCE_GONE,
                            format!(
                                "copy source `{}` has no pixels yet; the copy waits for its asset",
                                source.display()
                            ),
                        ),
                    );
                } else {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::COPY_SOURCE_GONE,
                            format!(
                                "copy source `{}` has no pixels; the target keeps its pixels",
                                source.display()
                            ),
                        ),
                    );
                }
                return false;
            }
            upper
        };
        let blank_size = if source_missing && blank_if_source_missing {
            self.tree.nodes.get(dest).and_then(|node| {
                let width = u32::try_from(self.query_layer_size(&node.layer, true).ok()?).ok()?;
                let height = u32::try_from(self.query_layer_size(&node.layer, false).ok()?).ok()?;
                (width > 0 && height > 0).then_some(SizeU32 { width, height })
            })
        } else {
            None
        };

        let copy_id = CopyId(self.surfaces.next_copy());
        if texture_copy {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::COPY_UNSUPPORTED,
                    "TEXCOPY is a multi-part tile paste; pixels are not produced, so the target layer keeps its texture and keeps drawing",
                ),
            );
            return true;
        }
        let refusal = cpu_refusal;
        let blank = match (&frame_source, &frozen) {
            (None, None) => match blank_size {
                Some(size) => match crate::FrozenFill::new(size, [0; 4]) {
                    Some(fill) => Some(crate::FrozenSurface::Fill(fill)),
                    None => return false,
                },

                None => {
                    if source_missing {
                        self.push_diag(
                            "CGACT",
                            error::recoverable(
                                error::code::COPY_SOURCE_GONE,
                                format!(
                                    "copy source `{}` does not exist and the target is not clear; the target keeps its pixels",
                                    source.display()
                                ),
                            ),
                        );
                        return true;
                    }
                    None
                }
            },

            _ => None,
        };
        let frame_size = frame_source.as_ref().map(|(_, target)| match target {
            crate::pass::PassTarget::Screen => crate::state::query::viewport_to_size(self.config.viewport),

            crate::pass::PassTarget::Offscreen(id) => {
                self.tree.nodes.get(id).map_or(SizeU32 { width: 0, height: 0 }, |node| {
                    self.set_canvas_size(id, &node.layer)
                })
            }
        });
        let empty = SizeU32 { width: 0, height: 0 };
        let base = match (frozen.as_ref(), blank.as_ref()) {
            (Some(surface), _) => surface.size(),
            (None, Some(blank)) => blank.size(),
            (None, None) => frame_size.unwrap_or(empty),
        };
        let display = snapshot_region_display(base, region).map_or(base, |(display, _)| display);
        let command = self.surface_command(dest, copy_op(region, display), Some(source));
        let started = std::time::Instant::now();
        let surface = match (&frame_source, &frozen, &blank) {
            (Some((frame, target)), cpu, _) => {
                let mut inputs = vec![SurfaceInput::Frame(Rc::clone(frame), target.clone())];
                if let Some(cpu) = cpu {
                    inputs.push(SurfaceInput::Surface(Rc::new(cpu.clone())));
                }
                match self.surfaces.execute_surface(&command, &inputs) {
                    SurfaceOutcome::Gpu(gpu) => gpu.surface.shared(HoldKind::Snapshot),

                    SurfaceOutcome::Cpu => match cpu {
                        Some(cpu) => {
                            let cropped = cpu.clone().copy_region(region, display);
                            self.surfaces
                                .note_kernel(crate::surface::SurfaceCommandKind::Copy, started);
                            cropped
                        }

                        None => match refusal {
                            Some(refusal) => {
                                return self.handle_freeze_refusal(
                                    refusal,
                                    source,
                                    dest,
                                    kind,
                                    CopyOffsetPair { x, y, x2, y2 },
                                    &request,
                                );
                            }

                            None => return false,
                        },
                    },
                }
            }

            (None, Some(surface), _) => {
                let inputs = [SurfaceInput::Surface(Rc::new(surface.clone()))];
                match self.surfaces.execute_surface(&command, &inputs) {
                    SurfaceOutcome::Gpu(gpu) => gpu.surface.shared(HoldKind::Snapshot),

                    SurfaceOutcome::Cpu => {
                        let cropped = surface.shared(HoldKind::Snapshot).copy_region(region, display);
                        self.surfaces.note_kernel(command.op.kind(), started);
                        cropped
                    }
                }
            }

            (None, None, Some(blank)) => blank.clone(),

            (None, None, None) => match refusal {
                Some(refusal) => {
                    return self.handle_freeze_refusal(
                        refusal,
                        source,
                        dest,
                        kind,
                        CopyOffsetPair { x, y, x2, y2 },
                        &request,
                    );
                }

                None => return false,
            },
        };
        if self.drain_readback_failure("CGACT") {
            return false;
        }
        self.text.glyph_chains.remove(dest);
        self.surfaces.frozen_pixels.insert(
            copy_id,
            FrozenVersion {
                owner: dest.clone(),
                surface: surface.shared(HoldKind::Snapshot),
                tinted_glyph: false,
            },
        );
        self.publish_surface(command, copy_id, Rc::new(surface));
        self.bind_copy(kind, source, dest, copy_id);
        if dest != source
            && self.text.text_pending(source)
            && let Some(texts) = self.text.text_draws.get(source)
        {
            let draws: Vec<_> = texts.draws.iter().cloned().collect();
            for draw in draws {
                self.push_text_draw(dest, draw);
            }
        }
        true
    }

    fn handle_freeze_refusal(
        &mut self,
        refusal: crate::surface::FreezeRefusal,
        source: &LayerId,
        dest: &LayerId,
        kind: CopyKind,
        offsets: CopyOffsetPair,
        request: &CopyRequest<'_>,
    ) -> bool {
        self.surfaces.surfaces.borrow_mut().note_freeze_refusal(refusal);
        if refusal.permanent() {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    format!(
                        "copy source `{}` cannot be frozen: {}; the target keeps its pixels",
                        source.display(),
                        refusal.name()
                    ),
                ),
            );
            return true;
        }
        if let CopyRequest::Kind(_) = request {
            self.surfaces.defer_copy(kind, source, dest, offsets);
            self.copy_deferred_attributes(kind, source, dest);
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::COPY_SOURCE_GONE,
                    format!(
                        "copy source `{}` was not frozen: {}; the copy waits for the next tick",
                        source.display(),
                        refusal.name()
                    ),
                ),
            );
        }
        false
    }

    fn copy_deferred_attributes(&mut self, kind: CopyKind, source: &LayerId, dest: &LayerId) {
        if kind == CopyKind::Copy && source != dest {
            let attrs = self.tree.nodes.get(source).map(|node| Rc::clone(&node.layer));
            if let (Some(attrs), Some(node)) = (attrs, self.tree.nodes.get_mut(dest)) {
                copy_attributes(&attrs, Rc::make_mut(&mut node.layer));
            }
        }
    }

    pub(crate) fn bind_copy(&mut self, kind: CopyKind, source: &LayerId, dest: &LayerId, copy_id: CopyId) {
        self.copy_deferred_attributes(kind, source, dest);
        if dest != source {
            self.clear_layer_texts(dest);
        }

        let copied_flag = self
            .tree
            .nodes
            .get(source)
            .is_some_and(|n| self.layer_pixel_alpha(&n.layer));
        if let Some(node) = self.tree.nodes.get_mut(dest) {
            let layer = Rc::make_mut(&mut node.layer);
            layer.texture = TextureRef::Snapshot(copy_id);
            if copied_flag {
                layer.alpha_aware = true;
            }

            layer.kind = LayerKind::Image { size: None };
            layer.display_rect = Some(copy_id);
            layer.fill = None;
            layer.set_texture_status(LayerStatus::Executable);
        }
        self.tree.invalidate_order(dest);
    }
}
