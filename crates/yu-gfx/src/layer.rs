mod layer_group;
pub use layer_group::Layer;

pub mod blend;
pub use blend::{
    BlendConfidence, BlendFactor, BlendMode, BlendOp, FixedPipelineState, StageArg, StageOp,
    StageState, TextureFactorRule,
};
mod affine;
pub use affine::{mask_transition_alpha, mask_transition_normal, Affine, Transform, Transition};

use std::collections::BTreeMap;

use yu_model::value::Value;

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

    pub fn as_str_lossy(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.0)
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

    pub fn as_px(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::Float(f) if f.is_finite() => Some(f.round() as i64),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Str(b) => Some(b),
            _ => None,
        }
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
pub enum TextureRef {
    Asset(Vec<u8>),

    SolidBlack1x1,

    Offscreen(LayerId),

    Snapshot(CopyId),

    Movie { asset: Vec<u8>, frame: u32 },

    None,
}

pub use yu_model::event::MovieInfo;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Bmp,
    Jpg,
    Gif,

    Psb,

    Webp,

    Ydg,

    Jxl,

    Qoi,

    Avif,

    Other(u8),
}

impl ImageFormat {
    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Png,
            2 => Self::Bmp,
            3 => Self::Jpg,
            4 => Self::Gif,
            5 => Self::Psb,
            other => Self::Other(other),
        }
    }

    pub fn from_code_v500(code: u8) -> Self {
        match code {
            1 => Self::Bmp,
            2 => Self::Png,
            3 => Self::Jpg,
            4 => Self::Gif,
            5 => Self::Ydg,
            6 => Self::Webp,
            7 => Self::Jxl,
            8 => Self::Qoi,
            9 => Self::Avif,
            other => Self::Other(other),
        }
    }

    pub fn extension(self) -> Option<&'static str> {
        match self {
            Self::Png => Some(".png"),
            Self::Bmp => Some(".bmp"),
            Self::Jpg => Some(".jpg"),
            Self::Gif => Some(".gif"),
            Self::Psb => Some(".psb"),
            Self::Webp => Some(".webp"),
            Self::Ydg => Some(".ydg"),
            Self::Jxl => Some(".jxl"),
            Self::Qoi => Some(".qoi"),
            Self::Avif => Some(".avif"),
            Self::Other(_) => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Bmp => "bmp",
            Self::Jpg => "jpg",
            Self::Gif => "gif",
            Self::Psb => "psb",
            Self::Webp => "webp",
            Self::Ydg => "ydg",
            Self::Jxl => "jxl",
            Self::Qoi => "qoi",
            Self::Avif => "avif",
            Self::Other(_) => "other",
        }
    }
}

pub fn fixed_pipeline_alpha(a: i16) -> f64 {
    f64::from(crate::surface::composite::layer_alpha(a)) / 255.0
}

pub fn shader_alpha(a: i16) -> f64 {
    f64::from(a) / 256.0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub texture: TextureRef,

    pub raw: Vec<i32>,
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
