use std::rc::Rc;

use crate::HoldKind;
use crate::error;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::TextureRef;
use crate::state::GfxState;
use crate::surface::Pixels;
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;

#[derive(Clone, Debug)]
struct TransitionKernel<'a> {
    base: &'a crate::FrozenSurface,
    from: &'a crate::FrozenSurface,
    to: &'a crate::FrozenSurface,
    mask: Option<&'a Rc<crate::FrozenSurface>>,
    anchored: bool,
    dx: i64,
    dy: i64,
    blend: i64,
    blend2: Option<i64>,
}

pub(crate) struct CgactTransitionBlend {
    pub mask: Option<LayerId>,
    pub blend: i64,
    pub blend2: Option<i64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub is_t2: bool,
}

impl GfxState {
    fn transition_version(
        &mut self,
        from: &LayerId,
        to: &LayerId,
        dst: &LayerId,
        params: &CgactTransitionBlend,
    ) -> bool {
        let CgactTransitionBlend {
            mask,
            blend,
            blend2,
            x,
            y,
            is_t2,
        } = params;
        let (blend, blend2, is_t2) = (*blend, *blend2, *is_t2);
        if self.text.text_pending(dst) {
            return false;
        }
        let anchored = is_t2 || x.is_some() || y.is_some();
        let (dx, dy) = (x.unwrap_or(0.0).round() as i64, y.unwrap_or(0.0).round() as i64);
        let Some(mut from_surface) = self.layer_surface_without_text(from) else {
            return false;
        };
        if from != dst
            && let Some(texts) = self.text.text_draws.get(from)
            && !texts.draws.is_empty()
        {
            let draws: Vec<_> = texts.draws.iter().cloned().collect();
            from_surface = match self.text.paint_frozen_texts(from_surface, &draws) {
                Ok(painted) => painted,
                Err(_) => return false,
            };
        }
        let Some(mut to_surface) = self.layer_surface_without_text(to) else {
            return false;
        };
        if let Some(texts) = self.text.text_draws.get(to)
            && !texts.draws.is_empty()
        {
            let draws: Vec<_> = texts.draws.iter().cloned().collect();
            to_surface = match self.text.paint_frozen_texts(to_surface, &draws) {
                Ok(painted) => painted,
                Err(_) => return false,
            };
        }
        let Some(base_surface) = self.layer_surface(dst) else {
            return false;
        };
        let mask_surface = match mask {
            Some(mask_id) => match self.layer_surface(mask_id) {
                Some(surface) => Some(Rc::new(surface)),
                None => return false,
            },
            None => None,
        };
        let command = self.surface_command(
            dst,
            crate::surface::command::SurfaceOp::Transition {
                masked: mask.is_some(),
                dx: if anchored { dx } else { 0 },
                dy: if anchored { dy } else { 0 },
                blend,
                blend2: if anchored { blend2 } else { None },
            },
            Some(from),
        );
        let mut inputs = vec![
            SurfaceInput::Surface(Rc::new(base_surface.clone())),
            SurfaceInput::Surface(Rc::new(from_surface.clone())),
            SurfaceInput::Surface(Rc::new(to_surface.clone())),
        ];
        if let Some(mask_surface) = &mask_surface {
            inputs.push(SurfaceInput::Surface(Rc::clone(mask_surface)));
        }
        let started = std::time::Instant::now();
        let (surface, alpha_aware) = match self.surfaces.execute_surface(&command, &inputs) {
            SurfaceOutcome::Gpu(gpu) => ((*gpu.surface).clone(), gpu.alpha_aware.unwrap_or(true)),
            SurfaceOutcome::Cpu => {
                let surface = self.transition_kernel(TransitionKernel {
                    base: &base_surface,
                    from: &from_surface,
                    to: &to_surface,
                    mask: mask_surface.as_ref(),
                    anchored,
                    dx,
                    dy,
                    blend,
                    blend2,
                });
                self.surfaces
                    .note_kernel(crate::surface::SurfaceCommandKind::Transition, started);
                (surface, true)
            }
        };
        if self.drain_readback_failure("CGACT") {
            return false;
        }
        self.publish_layer_command(dst, command, surface, alpha_aware, false)
    }

    fn transition_kernel(&self, kernel: TransitionKernel<'_>) -> crate::FrozenSurface {
        let TransitionKernel {
            base: base_surface,
            from: from_surface,
            to: to_surface,
            mask: mask_surface,
            anchored,
            dx,
            dy,
            blend,
            blend2,
        } = kernel;
        let from_tex = from_surface.to_texture();
        let to_tex = to_surface.to_texture();
        let display = base_surface.size();
        if anchored {
            let base = base_surface.to_texture();
            let out = match mask_surface {
                Some(mask_surface) => {
                    let mask_tex = mask_surface.to_texture();
                    crate::surface::transition::transition2_into(
                        base,
                        &from_tex,
                        &to_tex,
                        &mask_tex,
                        crate::surface::transition::Transition2Params {
                            dx,
                            dy,
                            set: blend,
                            set2: blend2.unwrap_or(0),
                        },
                    )
                }

                None => crate::surface::transition::transition_into(base, &from_tex, &to_tex, dx, dy, blend),
            };
            crate::FrozenSurface::Asset(crate::surface::FrozenAsset::from_full_pixels(
                Rc::default(),
                None,
                Pixels::new_as(out, HoldKind::LiveSurface),
            ))
            .with_display(display)
        } else {
            let size = base_surface.canvas();
            let blended = crate::surface::transition::blend_transition_images(
                &from_tex,
                &to_tex,
                blend,
                Some((size.width, size.height)),
            );
            crate::FrozenSurface::Asset(crate::surface::FrozenAsset::from_full_pixels(
                Rc::default(),
                None,
                Pixels::new_as(blended, HoldKind::LiveSurface),
            ))
            .with_display(display)
        }
    }

    pub(crate) fn cgact_transition(
        &mut self,
        from: &LayerId,
        to: Option<LayerId>,
        dst: Option<LayerId>,
        params: CgactTransitionBlend,
    ) {
        let CgactTransitionBlend {
            mask,
            blend,
            blend2,
            x,
            y,
            is_t2,
        } = params;
        let label = if is_t2 { "TRANSITION2" } else { "TRANSITION" };
        let dst_slot = if is_t2 { "ID4" } else { "ID3" };
        let Some(to) = to else {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{label} missing ID2 (the second source)"),
                ),
            );
            return;
        };
        let Some(dst) = dst else {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{label} missing {dst_slot} (the output layer)"),
                ),
            );
            return;
        };
        if is_t2 && mask.is_none() {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    "TRANSITION2 missing ID3 (the mask); no downgrade to TRANSITION",
                ),
            );
            return;
        }
        self.retry_deferred_ops();
        let sources = {
            let mut sources = vec![from, &to];
            if let Some(mask) = &mask {
                sources.push(mask);
            }
            sources
        };
        if sources.iter().any(|id| self.surfaces.has_deferred_ops(id)) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!("{label} source pixels are still queued behind a pending op; the output keeps its pixels"),
                ),
            );
            return;
        }
        for id in &sources {
            if !self.tree.nodes.contains_key(*id) {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("{label} source `{}` does not exist", id.display()),
                    ),
                );
                return;
            }
        }
        if !self.tree.nodes.contains_key(&dst) && !self.create_cgact_target(&dst, TextureRef::None, None) {
            return;
        }
        if self.tree.nodes.get(&dst).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!("{label} output is a layer group: write-to-composite-texture semantics are not evidenced"),
                ),
            );
            return;
        }

        for id in &sources {
            let ok = self.tree.nodes.get(*id).is_some_and(|n| {
                !n.layer.is_group()
                    && matches!(
                        n.layer.texture,
                        TextureRef::Asset(_)
                            | TextureRef::Snapshot(_)
                            | TextureRef::SolidBlack1x1
                            | TextureRef::Movie { .. }
                    )
                    && n.layer.texture_status == LayerStatus::Executable
                    && match &n.layer.texture {
                        TextureRef::Snapshot(sid) => self.surfaces.frozen_pixels.contains_key(sid),
                        _ => true,
                    }
            });
            if !ok {
                let why = "gfx.imageop.copy_source.unsupported";
                if let Some(node) = self.tree.nodes.get_mut(*id) {
                    Rc::make_mut(&mut node.layer).set_texture_status(LayerStatus::Unimplemented(why));
                }
                self.push_diag(
                    "CGACT",
                    error::unimplemented(
                        error::code::IMAGEOP_UNSUPPORTED,
                        format!("{label} source `{}` pixels cannot be resolved: {why}", id.display()),
                    ),
                );
                return;
            }
        }
        if self.transition_version(
            from,
            &to,
            &dst,
            &CgactTransitionBlend {
                mask: mask.clone(),
                blend,
                blend2,
                x,
                y,
                is_t2,
            },
        ) {
            return;
        }
        self.push_diag(
            "CGACT",
            error::recoverable(
                error::code::IMAGEOP_UNSUPPORTED,
                format!(
                    "{label} output `{}` could not be produced at command time: a source or the output has no pixels yet; the output keeps its pixels",
                    dst.display()
                ),
            ),
        );
    }
}
