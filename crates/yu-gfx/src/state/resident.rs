use std::rc::Rc;

use smallvec::SmallVec;

use crate::CopyId;
use crate::CopySource;
use crate::FrozenSurface;
use crate::LayerId;
use crate::TextureRef;
use crate::op::CopyRegion;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;
use crate::surface::SurfaceAuthority;
use crate::surface::SurfaceCommand;
use crate::surface::SurfaceCommandKind;
use crate::surface::SurfaceEntry;
use crate::surface::SurfaceKey;
use crate::surface::SurfaceSink;
use crate::surface::SurfaceSource;
use crate::surface::SurfaceStats;
use crate::surface::SurfaceVersion;
use crate::surface::command::SurfaceOp;
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;

impl GfxState {
    pub fn surface_stats(&self) -> SurfaceStats {
        let mut stats = self.surfaces.surfaces.borrow().stats();
        stats.cpu_pixels_bytes += self
            .surfaces
            .frozen_pixels
            .values()
            .map(|version| version.surface.cpu_pixels_bytes())
            .sum::<usize>();
        (stats.gpu_snapshot_bytes, stats.gpu_snapshot_versions) = self.gpu_snapshot_ledger();
        stats
    }

    pub(crate) fn note_kernel(&mut self, kind: SurfaceCommandKind, started: std::time::Instant) {
        self.surfaces.surfaces.borrow_mut().note_kernel(kind, started.elapsed());
    }

    pub(crate) fn record_copy_source(&mut self, source: &LayerId, missing: bool, group: bool) {
        let kind = if missing {
            CopySource::Missing
        } else if group {
            if self.is_main_group(source) {
                CopySource::Root
            } else {
                CopySource::Group
            }
        } else if self
            .tree
            .nodes
            .get(source)
            .is_some_and(|node| matches!(node.layer.texture, TextureRef::Snapshot(_)))
        {
            CopySource::Snapshot
        } else {
            CopySource::Layer
        };
        self.surfaces.surfaces.borrow_mut().note_copy_source(kind);
    }

    pub fn surface_authority(&self, layer: &LayerId) -> SurfaceAuthority {
        self.surfaces.surfaces.borrow().authority(layer)
    }

    pub fn surface_table(&self) -> Vec<SurfaceEntry> {
        let mut entries: Vec<SurfaceEntry> = self.surfaces.surfaces.borrow().entries().collect();
        entries.sort_by(|a, b| a.layer.cmp(&b.layer));
        entries
    }

    pub fn surface_version(&self, layer: &LayerId) -> Option<Rc<SurfaceVersion>> {
        self.surfaces.surfaces.borrow().current(layer)
    }

    pub fn surface_commands(&self) -> Vec<SurfaceCommand> {
        self.surfaces.surfaces.borrow().commands().to_vec()
    }

    pub fn set_surface_sink(&mut self, sink: Box<dyn SurfaceSink>) {
        self.surfaces.surfaces.borrow_mut().set_sink(sink);
    }

    pub(crate) fn resident_version(&self, layer: &LayerId) -> Option<Rc<SurfaceVersion>> {
        self.surfaces.surfaces.borrow().current(layer)
    }

    pub(crate) fn resident_surface(&self, layer: &LayerId) -> Option<FrozenSurface> {
        Some((*self.resident_version(layer)?.content).clone())
    }

    pub(crate) fn install_resident(&self, layer: &LayerId, surface: Rc<FrozenSurface>) -> Rc<SurfaceVersion> {
        let seq = self.tree.texture_seq;
        let source = self
            .tree
            .nodes
            .get(layer)
            .map_or(SurfaceSource::Texture(TextureRef::None), |node| {
                SurfaceSource::Texture(node.layer.texture.clone())
            });
        self.surfaces.surfaces.borrow_mut().install(layer, seq, source, surface)
    }

    pub(crate) fn surface_command(&self, target: &LayerId, op: SurfaceOp, source: Option<&LayerId>) -> SurfaceCommand {
        let store = self.surfaces.surfaces.borrow();
        let mut sources = SmallVec::new();
        if matches!(op, SurfaceOp::Copy { .. }) {
            if let Some(source) = source {
                sources.push(self.surface_source(source));
            }
        } else {
            sources.push(self.surface_source(target));
            if let Some(source) = source
                && source != target
            {
                sources.push(self.surface_source(source));
            }
        }
        SurfaceCommand {
            seq: self.tree.texture_seq,
            target: SurfaceKey {
                layer: target.clone(),
                epoch: store.epoch(target),
            },
            op,
            sources,
            result: store.reserve(),
        }
    }

    pub(crate) fn surface_sink_supports(&self, op: &SurfaceOp) -> bool {
        self.surfaces.surfaces.borrow().supports(op)
    }

    pub(crate) fn execute_surface(&mut self, command: &SurfaceCommand, inputs: &[SurfaceInput]) -> SurfaceOutcome {
        let outcome = self.surfaces.surfaces.borrow_mut().execute(command, inputs);
        self.surfaces
            .surface_edit_on_gpu
            .set(matches!(outcome, SurfaceOutcome::Gpu(_)));
        outcome
    }

    pub(crate) fn publish_surface(
        &mut self,
        command: SurfaceCommand,
        snapshot: CopyId,
        surface: Rc<FrozenSurface>,
    ) -> Rc<SurfaceVersion> {
        self.surfaces
            .surfaces
            .borrow_mut()
            .publish(command, Some(snapshot), surface)
    }

    pub(crate) fn publish_layer_command(
        &mut self,
        target: &LayerId,
        command: SurfaceCommand,
        surface: FrozenSurface,
        alpha_aware: bool,
        clear_texts: bool,
    ) -> bool {
        let copy_id = CopyId(self.next_copy());
        self.publish_surface(command, copy_id, Rc::new(surface.clone()));
        self.surfaces.frozen_pixels.insert(
            copy_id,
            crate::state::FrozenVersion {
                owner: target.clone(),
                surface,
                tinted_glyph: false,
            },
        );
        let Some(node) = self.tree.nodes.get_mut(target) else {
            return false;
        };
        let layer = Rc::make_mut(&mut node.layer);
        layer.texture = TextureRef::Snapshot(copy_id);
        if layer.display_rect.is_some() {
            layer.display_rect = Some(copy_id);
        }
        layer.fill = None;
        layer.alpha_aware = alpha_aware;
        self.invalidate_order(target);
        if clear_texts {
            self.clear_layer_texts(target);
        }
        true
    }

    pub(crate) fn surface_source(&self, layer: &LayerId) -> SurfaceSource {
        self.resident_version(layer).map_or_else(
            || {
                SurfaceSource::Texture(
                    self.tree
                        .nodes
                        .get(layer)
                        .map_or(TextureRef::None, |node| node.layer.texture.clone()),
                )
            },
            |version| SurfaceSource::Version(version.id),
        )
    }

    pub(crate) fn retire_surface_versions(&mut self) {
        let nodes = &self.tree.nodes;
        self.surfaces.surfaces.borrow_mut().retire_stale(|layer, version| {
            version.snapshot.is_some_and(|id| {
                nodes
                    .get(layer)
                    .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(id))
            })
        });
        self.enforce_snapshot_gpu_budget();
    }
}

pub(crate) fn command_op(edit: &SurfaceEdit<'_>) -> SurfaceOp {
    match edit {
        SurfaceEdit::PageClear => SurfaceOp::PageClear,
        SurfaceEdit::Meido(gain) => SurfaceOp::Meido(*gain),
        SurfaceEdit::Draw(_) => SurfaceOp::Glyph,
        SurfaceEdit::Text(draw, _) => SurfaceOp::Text((*draw).clone()),
        SurfaceEdit::Mask(..) => SurfaceOp::Mask,
        SurfaceEdit::Merge(_, _, blend) => SurfaceOp::Merge(*blend),
        SurfaceEdit::Scale(_, size, linear, region) => SurfaceOp::Scale {
            size: *size,
            linear: *linear,
            region: *region,
        },
        SurfaceEdit::ScaleHundredths(_, size, region) => SurfaceOp::ScaleHundredths {
            size: *size,
            region: *region,
        },
        SurfaceEdit::Size4(_, size, region, supersample) => SurfaceOp::Size4 {
            size: *size,
            region: *region,
            supersample: *supersample,
        },
        SurfaceEdit::Rotation(_, degrees, reuse) => SurfaceOp::Rotation {
            degrees: *degrees,
            reuse: *reuse,
        },
        SurfaceEdit::Resize(_, x, y, x2, y2) => SurfaceOp::Resize {
            x: *x,
            y: *y,
            x2: *x2,
            y2: *y2,
        },
        SurfaceEdit::Transform(transform) => SurfaceOp::Transform(*transform),
        SurfaceEdit::Filter(_, region, op) => SurfaceOp::Filter {
            region: *region,
            op: *op,
        },
        SurfaceEdit::Repaint(paint, region) => SurfaceOp::Repaint {
            paint: *paint,
            region: *region,
        },
    }
}

pub(crate) fn copy_op(region: CopyRegion, display: crate::SizeU32) -> SurfaceOp {
    SurfaceOp::Copy { region, display }
}

pub(crate) fn edit_source<'a>(edit: &SurfaceEdit<'a>) -> Option<&'a LayerId> {
    match edit {
        SurfaceEdit::Scale(input, ..)
        | SurfaceEdit::ScaleHundredths(input, ..)
        | SurfaceEdit::Size4(input, ..)
        | SurfaceEdit::Rotation(input, ..)
        | SurfaceEdit::Resize(input, ..)
        | SurfaceEdit::Filter(input, ..)
        | SurfaceEdit::Mask(input, _)
        | SurfaceEdit::Merge(input, ..) => Some(input),
        SurfaceEdit::PageClear
        | SurfaceEdit::Meido(_)
        | SurfaceEdit::Draw(_)
        | SurfaceEdit::Text(..)
        | SurfaceEdit::Transform(_)
        | SurfaceEdit::Repaint(..) => None,
    }
}
