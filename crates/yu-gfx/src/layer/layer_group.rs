use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: LayerId,

    pub seq: u64,

    pub z: i64,

    pub alpha: i16,
    pub pending_alpha: i16,
    pub pending_alpha_dirty: bool,

    pub blend: BlendMode,

    pub visible: bool,
    pub pending_visible: bool,
    pub pending_visible_dirty: bool,
    pub kind: LayerKind,
    pub texture: TextureRef,

    pub display_rect: Option<CopyId>,

    pub fill: Option<[u8; 4]>,

    pub parts: Vec<Part>,
    pub transform: Transform,

    pub mask: Option<LayerId>,

    pub transition: Option<Transition>,

    pub clip: Option<RectI>,

    pub tex: i64,

    pub alpha_aware: bool,

    pub movie: Option<MovieState>,

    pub status: LayerStatus,

    pub texture_status: LayerStatus,

    pub param_status: LayerStatus,

    pub extra: BTreeMap<std::rc::Rc<str>, EngineValue>,
}

impl Layer {
    pub fn set_pending_alpha(&mut self, value: i64, relative: bool) {
        let base = if relative { i64::from(self.alpha) } else { 0 };
        self.pending_alpha = base.saturating_add(value).clamp(0, 256) as i16;
        self.pending_alpha_dirty = true;
    }

    pub fn set_pending_visible(&mut self, value: bool) {
        self.pending_visible = value;
        self.pending_visible_dirty = true;
    }

    pub fn has_pending_ea(&self) -> bool {
        self.pending_visible_dirty || self.pending_alpha_dirty
    }

    pub fn flush_pending_ea(&mut self) -> bool {
        let before = (self.visible, self.alpha);
        if self.pending_visible_dirty {
            self.visible = self.pending_visible;
            self.pending_visible_dirty = false;
        }
        if self.pending_alpha_dirty {
            self.alpha = self.pending_alpha;
            self.pending_alpha_dirty = false;
        }
        before != (self.visible, self.alpha)
    }

    pub fn is_group(&self) -> bool {
        matches!(self.kind, LayerKind::Group { .. })
    }

    pub fn group_size(&self) -> Option<SizeU32> {
        match self.kind {
            LayerKind::Group { size } => size,
            LayerKind::Image { .. } => None,
        }
    }

    pub fn image_size(&self) -> Option<SizeU32> {
        match self.kind {
            LayerKind::Image { size } => size,
            LayerKind::Group { .. } => None,
        }
    }

    pub fn affine_scale(&self) -> (f64, f64) {
        (
            self.transform.affine.bx / 10000.0,
            self.transform.affine.by / 10000.0,
        )
    }

    pub(crate) fn refresh_status(&mut self) {
        self.status = match self.texture_status {
            LayerStatus::Executable => self.param_status,
            other => other,
        };
    }

    pub(crate) fn set_texture_status(&mut self, status: LayerStatus) {
        self.texture_status = status;
        self.refresh_status();
    }

    pub(crate) fn reset_status(&mut self) {
        self.texture_status = LayerStatus::Executable;
        self.param_status = LayerStatus::Executable;
        self.refresh_status();
    }
}
