use std::rc::Rc;

use smallvec::SmallVec;
use smallvec::smallvec;

use crate::CopyId;
use crate::FrozenSurface;
use crate::LayerId;
use crate::TextureRef;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;
use crate::surface::SurfaceAuthority;
use crate::surface::SurfaceCommand;
use crate::surface::SurfaceCommandKind;
use crate::surface::SurfaceSink;
use crate::surface::SurfaceSource;
use crate::surface::SurfaceStats;
use crate::surface::SurfaceVersion;

impl GfxState {
    pub fn surface_stats(&self) -> SurfaceStats {
        self.surfaces.borrow().stats()
    }

    pub fn surface_authority(&self, layer: &LayerId) -> SurfaceAuthority {
        self.surfaces.borrow().authority(layer)
    }

    pub fn surface_version(&self, layer: &LayerId) -> Option<Rc<SurfaceVersion>> {
        self.surfaces.borrow().current(layer)
    }

    pub fn surface_commands(&self) -> Vec<SurfaceCommand> {
        self.surfaces.borrow().commands().to_vec()
    }

    pub fn set_surface_sink(&mut self, sink: Box<dyn SurfaceSink>) {
        self.surfaces.borrow_mut().set_sink(sink);
    }

    pub(crate) fn resident_version(&self, layer: &LayerId) -> Option<Rc<SurfaceVersion>> {
        let version = self.surfaces.borrow().current(layer)?;
        (version.seq >= self.pixel_last_seq.get(layer).copied().unwrap_or(0)).then_some(version)
    }

    pub(crate) fn resident_surface(&self, layer: &LayerId) -> Option<FrozenSurface> {
        Some(self.resident_version(layer)?.content.clone())
    }

    pub(crate) fn has_log_readers(&self, layer: &LayerId) -> bool {
        self.image_log.iter().any(|op| {
            op.status == OpStatus::Executable
                && op.target.as_ref() != Some(layer)
                && (&op.source == layer || op.source2.as_ref() == Some(layer) || op.source3.as_ref() == Some(layer))
        }) || self.copy_log.iter().any(|copy| {
            copy.status == OpStatus::Executable
                && copy.dest != *layer
                && copy.source.layer() == Some(layer)
                && !self.frozen_pixels.contains_key(&copy.id)
                && self
                    .nodes
                    .get(&copy.dest)
                    .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(copy.id))
        })
    }

    pub(crate) fn install_resident(&self, layer: &LayerId, surface: FrozenSurface) -> Rc<SurfaceVersion> {
        let seq = self.pixel_last_seq.get(layer).copied().unwrap_or(0);
        let source = self
            .nodes
            .get(layer)
            .map_or(SurfaceSource::Texture(TextureRef::None), |node| {
                SurfaceSource::Texture(node.layer.texture.clone())
            });
        self.surfaces.borrow_mut().install(layer, seq, source, surface)
    }

    pub(crate) fn publish_surface(
        &mut self,
        target: &LayerId,
        snapshot: CopyId,
        surface: &FrozenSurface,
        kind: SurfaceCommandKind,
        sources: SmallVec<[SurfaceSource; 2]>,
    ) -> Rc<SurfaceVersion> {
        self.surfaces
            .borrow_mut()
            .publish(target, self.texture_seq, kind, sources, Some(snapshot), surface.clone())
    }

    pub(crate) fn edit_sources(&self, target: &LayerId, source: Option<&LayerId>) -> SmallVec<[SurfaceSource; 2]> {
        let mut sources = smallvec![self.surface_source(target)];
        if let Some(source) = source
            && source != target
        {
            sources.push(self.surface_source(source));
        }
        sources
    }

    pub(crate) fn surface_source(&self, layer: &LayerId) -> SurfaceSource {
        self.resident_version(layer).map_or_else(
            || {
                SurfaceSource::Texture(
                    self.nodes
                        .get(layer)
                        .map_or(TextureRef::None, |node| node.layer.texture.clone()),
                )
            },
            |version| SurfaceSource::Version(version.id),
        )
    }

    pub(crate) fn retire_surface_versions(&mut self) {
        let nodes = &self.nodes;
        self.surfaces.borrow_mut().retire_stale(|version| {
            version.snapshot.is_some_and(|id| {
                nodes
                    .get(&version.key.layer)
                    .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(id))
            })
        });
    }
}

pub(crate) fn command_kind(edit: &SurfaceEdit<'_>) -> SurfaceCommandKind {
    match edit {
        SurfaceEdit::PageClear => SurfaceCommandKind::Blank,
        SurfaceEdit::Draw(_) | SurfaceEdit::Repaint(..) => SurfaceCommandKind::Paint,
        SurfaceEdit::Meido(_) | SurfaceEdit::Filter(..) => SurfaceCommandKind::Filter,
        SurfaceEdit::Mask(..) => SurfaceCommandKind::Mask,
        SurfaceEdit::Merge(..) => SurfaceCommandKind::Merge,
        SurfaceEdit::Scale(..) | SurfaceEdit::ScaleHundredths(..) | SurfaceEdit::Size4(..) => SurfaceCommandKind::Scale,
        SurfaceEdit::Rotation(..) => SurfaceCommandKind::Rotation,
        SurfaceEdit::Resize(..) => SurfaceCommandKind::Resize,
        SurfaceEdit::Transform(_) => SurfaceCommandKind::Transform,
    }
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
        | SurfaceEdit::Transform(_)
        | SurfaceEdit::Repaint(..) => None,
    }
}
