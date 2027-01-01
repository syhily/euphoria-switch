mod affine;
pub mod blend;
mod texture;

use std::collections::BTreeMap;

pub use affine::Affine;
pub use affine::Transform;
pub use affine::Transition;
pub use affine::mask_transition_alpha;
pub use affine::mask_transition_normal;
pub use blend::BlendConfidence;
pub use blend::BlendFactor;
pub use blend::BlendMode;
pub use blend::BlendOp;
pub use blend::FixedPipelineState;
pub use blend::StageArg;
pub use blend::StageOp;
pub use blend::StageState;
pub use blend::TextureFactorRule;
pub use texture::CopyId;
pub use texture::ImageFormat;
pub use texture::TextureRef;
pub use yu_model::event::MovieInfo;
use yu_model::value::Value;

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

impl Default for Layer {
    fn default() -> Self {
        Self {
            id: LayerId(std::sync::Arc::from(&[][..])),
            seq: 0,
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Image { size: None },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            transform: Transform::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        }
    }
}

impl Layer {
    pub(crate) fn set_extra(&mut self, key: &str, value: EngineValue) {
        if let Some(slot) = self.extra.get_mut(key) {
            *slot = value;
        } else {
            self.extra.insert(std::rc::Rc::from(key), value);
        }
    }

    pub fn set_pending_alpha(&mut self, value: i64, relative: bool) {
        let base = if relative { i64::from(self.alpha) } else { 0 };
        self.pending_alpha = base.saturating_add(value).clamp(0, 256) as i16;
        self.pending_alpha_dirty = true;
    }

    pub fn set_pending_visible(&mut self, value: bool) {
        self.pending_visible = value;
        self.pending_visible_dirty = true;
    }

    pub(crate) fn has_pending_ea(&self) -> bool {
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
        (self.transform.affine.bx / 10000.0, self.transform.affine.by / 10000.0)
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

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LayerId(pub std::sync::Arc<[u8]>);

impl std::borrow::Borrow<[u8]> for LayerId {
    #[inline]
    fn borrow(&self) -> &[u8] {
        &self.0
    }
}

impl LayerId {
    pub fn new(bytes: impl AsRef<[u8]>) -> Self {
        Self(std::sync::Arc::from(bytes.as_ref()))
    }

    #[inline]
    pub fn from_slice(bytes: &[u8]) -> Self {
        Self(std::sync::Arc::from(bytes))
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn display_bytes(bytes: &[u8]) -> String {
        let mut s = String::new();
        for &b in bytes {
            if (0x20..0x7f).contains(&b) {
                s.push(b as char);
            } else {
                s.push_str(&format!("\\x{b:02x}"));
            }
        }
        s
    }

    pub fn display(&self) -> String {
        Self::display_bytes(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeU32 {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RectI {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovieOverlay {
    pub asset: Vec<u8>,
    pub rect: RectI,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubtitleOverlay {
    pub asset: Vec<u8>,
    pub rect: RectI,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovieState {
    pub asset: Vec<u8>,
    pub info: MovieInfo,
    pub frame: u32,
}

pub fn fixed_pipeline_alpha(a: i16) -> f64 {
    f64::from(crate::surface::composite::layer_alpha(a)) / 255.0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerKind {
    Image { size: Option<SizeU32> },
    Group { size: Option<SizeU32> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerStatus {
    Executable,
    Unimplemented(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub enum EngineValue {
    Int(i64),
    Float(f64),
    Str(Vec<u8>),
}

impl EngineValue {
    pub fn from_value(v: &Value) -> Self {
        match v {
            Value::Int(i) => Self::Int(*i),
            Value::Float(f) => Self::Float(*f),
            Value::Str(b) => Self::Str(b.clone()),
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::Float(f) if f.fract() == 0.0 => Some(*f as i64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(i) => Some(*i as f64),
            Self::Float(f) => Some(*f),
            Self::Str(_) => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Str(b) => Some(b),
            _ => None,
        }
    }
}
