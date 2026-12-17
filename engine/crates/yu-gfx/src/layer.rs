use std::collections::BTreeMap;

use yu_rt::value::Value;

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

pub use yu_rt::event::MovieInfo;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlendMode {
    Normal,
    Add,
    Subtract,
    Multiply,
    Divide,
    Screen,
    Lighten,
    Darken,
    Difference,
    Exclusion,
    Overlay,
    ColorDodge,
    ColorBurn,
    LinearBurn,
    HardLight,
    SoftLight,
    VividLight,
    LinearLight,
    PinLight,
}

impl BlendMode {
    pub const ALL: [BlendMode; 19] = [
        BlendMode::Normal,
        BlendMode::Add,
        BlendMode::Subtract,
        BlendMode::Multiply,
        BlendMode::Divide,
        BlendMode::Screen,
        BlendMode::Lighten,
        BlendMode::Darken,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Overlay,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::LinearBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::VividLight,
        BlendMode::LinearLight,
        BlendMode::PinLight,
    ];

    pub fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::Normal,
            1 => Self::Add,
            2 => Self::Subtract,
            3 => Self::Multiply,
            4 => Self::Divide,
            5 => Self::Screen,
            6 => Self::Lighten,
            7 => Self::Darken,
            8 => Self::Difference,
            9 => Self::Exclusion,
            10 => Self::Overlay,
            11 => Self::ColorDodge,
            12 => Self::ColorBurn,
            13 => Self::LinearBurn,
            14 => Self::HardLight,
            15 => Self::SoftLight,
            16 => Self::VividLight,
            17 => Self::LinearLight,
            18 => Self::PinLight,
            _ => return None,
        })
    }

    pub const fn code(self) -> u8 {
        match self {
            Self::Normal => 0,
            Self::Add => 1,
            Self::Subtract => 2,
            Self::Multiply => 3,
            Self::Divide => 4,
            Self::Screen => 5,
            Self::Lighten => 6,
            Self::Darken => 7,
            Self::Difference => 8,
            Self::Exclusion => 9,
            Self::Overlay => 10,
            Self::ColorDodge => 11,
            Self::ColorBurn => 12,
            Self::LinearBurn => 13,
            Self::HardLight => 14,
            Self::SoftLight => 15,
            Self::VividLight => 16,
            Self::LinearLight => 17,
            Self::PinLight => 18,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::Multiply => "multiply",
            Self::Divide => "divide",
            Self::Screen => "screen",
            Self::Lighten => "lighten",
            Self::Darken => "darken",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::Overlay => "overlay",
            Self::ColorDodge => "color_dodge",
            Self::ColorBurn => "color_burn",
            Self::LinearBurn => "linear_burn",
            Self::HardLight => "hard_light",
            Self::SoftLight => "soft_light",
            Self::VividLight => "vivid_light",
            Self::LinearLight => "linear_light",
            Self::PinLight => "pin_light",
        }
    }

    pub const fn manual_name(self) -> &'static str {
        match self {
            Self::Normal => "通常",
            Self::Add => "加算",
            Self::Subtract => "減算",
            Self::Multiply => "乗算",
            Self::Divide => "除算",
            Self::Screen => "スクリーン",
            Self::Lighten => "比較(明)",
            Self::Darken => "比較(暗)",
            Self::Difference => "差分",
            Self::Exclusion => "除外",
            Self::Overlay => "オーバーレイ",
            Self::ColorDodge => "覆い焼きカラー",
            Self::ColorBurn => "焼き込みカラー",
            Self::LinearBurn => "焼き込みリニア",
            Self::HardLight => "ハードライト",
            Self::SoftLight => "ソフトライト",
            Self::VividLight => "ビビッドライト",
            Self::LinearLight => "リニアライト",
            Self::PinLight => "ピンライト",
        }
    }

    pub const fn engine_effective(self) -> Self {
        match self {
            Self::Divide
            | Self::Difference
            | Self::Overlay
            | Self::ColorDodge
            | Self::ColorBurn
            | Self::LinearBurn
            | Self::HardLight
            | Self::SoftLight
            | Self::VividLight
            | Self::LinearLight
            | Self::PinLight => Self::Normal,
            other => other,
        }
    }

    pub fn fixed_state(self) -> Option<FixedPipelineState> {
        use BlendFactor as B;
        use BlendOp as O;
        use StageArg as A;
        use StageOp as P;

        let disable = StageState::disabled();
        Some(match self.engine_effective() {
            Self::Normal => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::SelectArg1,
                        color_arg1: Some(A::Texture),
                        color_arg2: None,
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::TFactor),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::LayerAlphaBlack,
                src_blend: B::SrcAlpha,
                dst_blend: B::InvSrcAlpha,
                blend_op: O::Add,
            },
            Self::Add => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::SelectArg1,
                        color_arg1: Some(A::Texture),
                        color_arg2: None,
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::SrcAlpha,
                dst_blend: B::One,
                blend_op: O::Add,
            },
            Self::Subtract => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::Zero,
                dst_blend: B::InvSrcColor,
                blend_op: O::RevSubtract,
            },
            Self::Multiply => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::SelectArg1,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    StageState {
                        color_op: P::ModulateAlphaAddColor,
                        color_arg1: Some(A::Current),
                        color_arg2: Some(A::Texture),
                        alpha_op: P::SelectArg1,
                        alpha_arg1: Some(A::Current),
                        alpha_arg2: None,
                    },
                ],
                texture_factor: TextureFactorRule::OpaqueWhite,
                src_blend: B::Zero,
                dst_blend: B::SrcColor,
                blend_op: O::Add,
            },
            Self::Screen => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    StageState {
                        color_op: P::ModulateAlphaAddColor,
                        color_arg1: Some(A::Current),
                        color_arg2: Some(A::Texture),
                        alpha_op: P::SelectArg1,
                        alpha_arg1: Some(A::Current),
                        alpha_arg2: None,
                    },
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::InvDestColor,
                dst_blend: B::One,
                blend_op: O::Add,
            },
            Self::Lighten => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::One,
                dst_blend: B::One,
                blend_op: O::Max,
            },
            Self::Darken => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    StageState {
                        color_op: P::ModulateAlphaAddColor,
                        color_arg1: Some(A::Current),
                        color_arg2: Some(A::TFactor),
                        alpha_op: P::SelectArg1,
                        alpha_arg1: Some(A::Current),
                        alpha_arg2: None,
                    },
                ],
                texture_factor: TextureFactorRule::OpaqueWhite,
                src_blend: B::One,
                dst_blend: B::One,
                blend_op: O::Min,
            },
            Self::Exclusion => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::InvDestColor,
                dst_blend: B::InvSrcColor,
                blend_op: O::Add,
            },
            _ => return None,
        })
    }

    pub const fn confidence(self) -> BlendConfidence {
        match self {
            Self::Normal => BlendConfidence::Likely,
            Self::Add | Self::Subtract => BlendConfidence::Confirmed,

            Self::Multiply | Self::Screen | Self::Lighten | Self::Darken | Self::Exclusion => {
                BlendConfidence::Likely
            }

            Self::Divide
            | Self::Difference
            | Self::Overlay
            | Self::ColorDodge
            | Self::ColorBurn
            | Self::LinearBurn
            | Self::HardLight
            | Self::SoftLight
            | Self::VividLight
            | Self::LinearLight
            | Self::PinLight => BlendConfidence::Unsupported,
        }
    }

    #[allow(clippy::unused_self)]
    pub const fn needs_shader(self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendConfidence {
    Confirmed,

    Likely,

    Unverified,

    Unimplemented,

    Unsupported,
}

impl BlendConfidence {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Likely => "likely",
            Self::Unverified => "unverified",
            Self::Unimplemented => "unimplemented",
            Self::Unsupported => "unsupported",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageOp {
    Disable,
    SelectArg1,
    SelectArg2,
    Modulate,
    ModulateAlphaAddColor,
}

impl StageOp {
    pub const fn d3d_code(self) -> u8 {
        match self {
            Self::Disable => 1,
            Self::SelectArg1 => 2,
            Self::SelectArg2 => 3,
            Self::Modulate => 4,
            Self::ModulateAlphaAddColor => 16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageArg {
    Diffuse,
    Current,
    Texture,
    TFactor,
}

impl StageArg {
    pub const fn d3d_code(self) -> u8 {
        match self {
            Self::Diffuse => 0,
            Self::Current => 1,
            Self::Texture => 2,
            Self::TFactor => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    InvSrcColor,
    SrcAlpha,
    InvSrcAlpha,
    DestColor,
    InvDestColor,
}

impl BlendFactor {
    pub const fn d3d_code(self) -> u8 {
        match self {
            Self::Zero => 1,
            Self::One => 2,
            Self::SrcColor => 3,
            Self::InvSrcColor => 4,
            Self::SrcAlpha => 5,
            Self::InvSrcAlpha => 6,
            Self::DestColor => 9,
            Self::InvDestColor => 10,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendOp {
    Add,
    Subtract,
    RevSubtract,
    Min,
    Max,
}

impl BlendOp {
    pub const fn d3d_code(self) -> u8 {
        match self {
            Self::Add => 1,
            Self::Subtract => 2,
            Self::RevSubtract => 3,
            Self::Min => 4,
            Self::Max => 5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageState {
    pub color_op: StageOp,
    pub color_arg1: Option<StageArg>,
    pub color_arg2: Option<StageArg>,
    pub alpha_op: StageOp,
    pub alpha_arg1: Option<StageArg>,
    pub alpha_arg2: Option<StageArg>,
}

impl StageState {
    pub const fn disabled() -> Self {
        Self {
            color_op: StageOp::Disable,
            color_arg1: None,
            color_arg2: None,
            alpha_op: StageOp::Disable,
            alpha_arg1: None,
            alpha_arg2: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFactorRule {
    LayerAlphaBlack,

    Unset,

    OpaqueWhite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedPipelineState {
    pub stages: [StageState; 2],
    pub texture_factor: TextureFactorRule,
    pub src_blend: BlendFactor,
    pub dst_blend: BlendFactor,
    pub blend_op: BlendOp,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Affine {
    pub bx: f64,
    pub by: f64,

    pub cx: f64,
    pub cy: f64,

    pub rx: f64,
    pub ry: f64,
    pub rz: f64,

    pub ex: f64,
    pub ey: f64,
    pub ez: f64,

    pub sd: i32,

    pub md: i32,

    pub qu: i8,

    pub flags: i16,
}

impl Affine {
    pub const fn engine_default() -> Self {
        Self {
            bx: 10000.0,
            by: 10000.0,
            cx: 0.0,
            cy: 0.0,
            rx: 0.0,
            ry: 0.0,
            rz: 0.0,
            ex: 0.0,
            ey: 0.0,
            ez: 0.0,
            sd: 0x80,
            md: 0x0080_8080,
            qu: 0,
            flags: 0,
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::engine_default()
    }

    pub fn has_unimplemented_effect_fields(&self) -> bool {
        self.rz != 0.0
            || self.ex != 0.0
            || self.ey != 0.0
            || self.sd != 0x80
            || self.md != 0x0080_8080
            || self.flags != 0
    }
}

impl Default for Affine {
    fn default() -> Self {
        Self::engine_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transform {
    pub x: f64,

    pub y: f64,

    pub affine: Affine,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub t: i16,

    pub ta: i16,

    pub tid: Option<LayerId>,

    pub tid_raw: Option<Vec<u8>>,

    pub tid_no: Option<i64>,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            t: 256,
            ta: 0,
            tid: None,
            tid_raw: None,
            tid_no: None,
        }
    }
}

impl Transition {
    pub fn fade_value(&self) -> Option<f64> {
        if self.ta < 0 {
            return None;
        }
        Some(f64::from(self.t.clamp(0, 256)))
    }

    pub fn is_complete(&self) -> bool {
        self.t >= 256
    }
}

pub fn mask_transition_alpha(mask_b: u8, t: i16, ta: i16, layer_a: i16) -> u8 {
    let t = i32::from(t.clamp(0, 256));
    let la = i32::from(layer_a.clamp(0, 256));
    if t <= 0 || la <= 0 {
        return 0;
    }
    let raw = if t >= 256 {
        256
    } else {
        let ta = i32::from(ta.clamp(0, 256));
        let m = i32::from(mask_b);
        if ta >= 256 {
            if m < 256 - t {
                0
            } else {
                256
            }
        } else {
            let v = ((m * ta) >> 1) + (ta >> 1) * t - 128 * ta + t;
            (v.min(255) + 1).max(0)
        }
    };
    let eff = (raw * la) >> 8;
    if eff <= 1 {
        0
    } else {
        ((f64::from(eff.min(256)) / 256.0) * 255.0).round() as u8
    }
}

pub fn mask_transition_normal(
    dst: [u8; 4],
    src: [u8; 4],
    mask: [u8; 4],
    t: i16,
    ta: i16,
    layer_a: i16,
    pixel_alpha: bool,
) -> Option<[u8; 4]> {
    let t = i32::from(t);
    let ta = i32::from(ta.clamp(0, 256));
    let la = i32::from(layer_a.clamp(0, 256));
    if t <= 0 || la <= 0 {
        return Some(dst);
    }
    if t >= 256 {
        return None;
    }
    let lut_weight = |m: i32| -> i32 {
        let raw = if ta >= 256 {
            if m < 256 - t {
                0
            } else {
                256
            }
        } else {
            let v = ((m * ta) >> 1) + (ta >> 1) * t - 128 * ta + t;
            let v = if v > 255 { 255 } else { v };
            v + 1
        };
        (raw * la) >> 8
    };
    let mut out = dst;
    let blue = i32::from(mask[2]);
    if pixel_alpha || la < 256 {
        let w = lut_weight(blue);
        if w <= 1 {
            return Some(dst);
        }
        if pixel_alpha {
            let prod = i32::from(src[3]) * w;
            for c in 0..3 {
                let d = i32::from(dst[c]);
                let s = i32::from(src[c]);
                out[c] = (d + (((s - d) * prod) >> 16)) as u8;
            }
        } else {
            for c in 0..3 {
                let d = i32::from(dst[c]);
                let s = i32::from(src[c]);
                out[c] = (d - (((d - s) * w) >> 8)) as u8;
            }
        }
        return Some(out);
    }
    if ta >= 256 {
        let w = lut_weight(blue);
        if w <= 1 {
            return Some(dst);
        }
        for c in 0..3 {
            let d = i32::from(dst[c]);
            let s = i32::from(src[c]);
            out[c] = (d - (((d - s) * w) >> 8)) as u8;
        }
        return Some(out);
    }
    let base = t + (ta >> 1) * t - 128 * ta;
    for c in 0..4 {
        let raw = i32::from(mask[c]) * (ta >> 1) + base;
        let w = raw.clamp(0, 255) + 1;
        let d = i32::from(dst[c]);
        let s = i32::from(src[c]);
        out[c] = (d + ((s * w) >> 8) - ((d * w) >> 8)) as u8;
    }
    Some(out)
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

    pub(crate) texture_status: LayerStatus,

    pub(crate) param_status: LayerStatus,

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

#[cfg(test)]
mod blend_table_tests {
    use super::*;

    #[test]
    fn blend_factors_match_0474_presenter_states() {
        // reverse/evidence/render_state_table.tsv: the SetRenderState values the real presenter
        // (FUN_0040d040) programs for MODE 0..9 (RE-EUPHORIA.md §8.1). Modes 4 and 8 issue no
        // blend states at all; the port renders them as Normal (engine_effective), which this
        // table only documents.
        // The game build's presenter (0x40d390) programs the same table
        // (`render_state_table_game.tsv`).
        let mut rows = 0;
        for line in [
            include_str!("../../../../reverse/evidence/render_state_table.tsv"),
            include_str!("../../../../reverse/evidence/render_state_table_game.tsv"),
        ]
        .iter()
        .flat_map(|text| text.lines().skip(1))
        {
            let mut fields = line.split('\t');
            let code: u8 = fields.next().unwrap().parse().unwrap();
            let src = fields.next().unwrap();
            let dst = fields.next().unwrap();
            let op = fields.next().unwrap();
            let state = BlendMode::from_code(i64::from(code))
                .unwrap()
                .fixed_state()
                .unwrap();
            if src == "-" {
                assert!(matches!(
                    BlendMode::from_code(i64::from(code)),
                    Some(BlendMode::Divide | BlendMode::Difference)
                ));
            } else {
                assert_eq!(state.src_blend.d3d_code().to_string(), src, "MODE {code}");
                assert_eq!(state.dst_blend.d3d_code().to_string(), dst, "MODE {code}");
                assert_eq!(state.blend_op.d3d_code().to_string(), op, "MODE {code}");
            }
            rows += 1;
        }
        assert_eq!(rows, 20);
    }

    /// `render_sampler_vectors_game.json` against the SDK run: every leaf identical (the D3D
    /// presenter `0x4599f8` -> `0x45ba18`, byte-identical, on a fake device for the yscfg switch
    /// combinations) and the diff report says so for all four cases.
    #[test]
    fn sampler_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/render_sampler_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/render_sampler_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_sampler_vectors_game_diff.flat.tsv"
        ));
        let mut identical = 0;
        for (path, value) in &diff {
            if path.ends_with(".identical") {
                assert_eq!(value, "true", "{path}");
                identical += 1;
            }
        }
        assert_eq!(identical, 4);
        assert_eq!(get(&diff, "identical_cases"), "4");
    }

    /// `render_state_vectors.json`: every `SetRenderState` / `SetTextureStageState` the presenter
    /// (0x40d040) issued against a fake device for MODE 0..9, decoded against
    /// `BlendMode::fixed_state()`. The game's stage-state enum is 1 COLOROP · 2 COLORARG1 ·
    /// 3 COLORARG2 · 4 ALPHAOP · 5 ALPHAARG1 · 6 ALPHAARG2; op/arg values are the D3D constants.
    /// `TEXTUREFACTOR` (state 60) is only written by MODE 0 (`a << 24`, layer alpha 256 in the
    /// harness), 3 and 7 (opaque white). The harness's layer is 4x4 with alpha 256, so `a` reads
    /// 0xff here.
    #[test]
    fn fixed_pipeline_states_match_0474_presenter_vectors() {
        use crate::test_evidence::{get, ints, nested_u8, rows};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/render_state_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/render_state_vectors_game.flat.tsv"
            )),
        ] {
            let pairs = |path: &str| -> Vec<(i64, i64)> {
                get(&evidence, path)
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split("],[")
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| {
                        let (a, b) = s.split_once(',').expect("pair");
                        (
                            a.trim().parse().expect("state"),
                            b.trim().parse().expect("value"),
                        )
                    })
                    .collect()
            };
            let triples = |path: &str| -> Vec<[u8; 3]> {
                nested_u8(get(&evidence, path))
                    .chunks(3)
                    .map(|c| [c[0], c[1], c[2]])
                    .collect()
            };
            let state_of = |m: BlendMode| m.fixed_state().expect("every mode has a port state");
            for code in 0..10 {
                let base = format!("mode_{code}");
                let src = ints(get(&evidence, &format!("{base}.srcblend")));
                let dst = ints(get(&evidence, &format!("{base}.destblend")));
                let ops = ints(get(&evidence, &format!("{base}.blendop")));
                let stage_rows = triples(&format!("{base}.texture_stage"));
                let states = pairs(&format!("{base}.render_states"));
                assert_eq!(
                    triples(&format!("{base}.draws")),
                    vec![[5, 2, 84]],
                    "MODE {code}: one TRIANGLESTRIP of 2 triangles, stride 84"
                );
                assert!(
                    get(&evidence, &format!("{base}.samplers")).trim() == "[]"
                        && get(&evidence, &format!("{base}.fvf")).trim() == "[]"
                        && get(&evidence, &format!("{base}.declaration")).trim() == "[]",
                    "MODE {code}: the presenter issues no sampler/FVF/declaration states"
                );
                let mode = BlendMode::from_code(code).unwrap();
                let state = state_of(mode);
                if mode.engine_effective() != mode {
                    assert!(
                        src.is_empty() && dst.is_empty() && ops.is_empty() && stage_rows.is_empty(),
                        "MODE {code} takes the shader path: no fixed-function states"
                    );
                    continue;
                }
                assert_eq!(
                    src,
                    vec![i64::from(state.src_blend.d3d_code())],
                    "MODE {code} SRCBLEND"
                );
                assert_eq!(
                    dst,
                    vec![i64::from(state.dst_blend.d3d_code())],
                    "MODE {code} DESTBLEND"
                );
                assert_eq!(
                    ops,
                    vec![i64::from(state.blend_op.d3d_code())],
                    "MODE {code} BLENDOP"
                );
                let texture_factor: Vec<i64> = states
                    .iter()
                    .filter(|(s, _)| *s == 60)
                    .map(|(_, v)| *v)
                    .collect();
                let expected_factor: Vec<i64> = match state.texture_factor {
                    TextureFactorRule::LayerAlphaBlack => vec![0xff00_0000],
                    TextureFactorRule::Unset => Vec::new(),
                    TextureFactorRule::OpaqueWhite => vec![0xffff_ffff],
                };
                let picked: Vec<(i64, i64)> = states
                    .iter()
                    .copied()
                    .filter(|(s, _)| matches!(s, 19 | 20 | 171))
                    .collect();
                assert_eq!(
                    picked,
                    vec![(19, src[0]), (20, dst[0]), (171, ops[0])],
                    "MODE {code}: SRCBLEND, DESTBLEND, BLENDOP in that order"
                );
                assert_eq!(texture_factor, expected_factor, "MODE {code} TEXTUREFACTOR");
                for stage in 0..3u8 {
                    let mut seen = [None; 7];
                    for [s, kind, value] in &stage_rows {
                        if *s == stage {
                            seen[usize::from(*kind)] = Some(*value);
                        }
                    }
                    if stage as usize >= state.stages.len() {
                        assert_eq!(
                            (seen[1], seen[4]),
                            (Some(1), Some(1)),
                            "MODE {code} stage {stage}: tail stages are DISABLE"
                        );
                        continue;
                    }
                    let model = &state.stages[usize::from(stage)];
                    let want = [
                        Some(model.color_op.d3d_code()),
                        model.color_arg1.map(|a| a.d3d_code()),
                        model.color_arg2.map(|a| a.d3d_code()),
                        Some(model.alpha_op.d3d_code()),
                        model.alpha_arg1.map(|a| a.d3d_code()),
                        model.alpha_arg2.map(|a| a.d3d_code()),
                    ];
                    for kind in 1..=6 {
                        assert_eq!(
                            seen[kind],
                            want[kind - 1],
                            "MODE {code} stage {stage} state {kind}"
                        );
                    }
                }
            }
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_state_vectors_game_diff.flat.tsv"
        ));
        for mode in 0..10 {
            assert_eq!(get(&diff, &format!("mode_{mode}.identical")), "true");
        }
        assert_eq!(get(&diff, "identical_modes"), "10");
    }
}

#[cfg(test)]
mod mask_transition_tests {
    use super::*;
    use crate::surface::composite::{blend_channel_shader, mul255};

    /// `p0_transition_mask_vectors_game.json` against the SDK run: every leaf identical (the
    /// transition LUT the game build's compositor builds at `0x768e00`, 17 920 entries exact
    /// against the integer reference, the masked jobs' per-channel reads, the image constructor's
    /// defaults and CG[MID]'s byte-0 copy) and the diff report says so for both suites.
    #[test]
    fn transition_mask_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p0_transition_mask_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p0_transition_mask_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p0_transition_mask_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "lut_and_polarity",
            "kernel_edges",
            "mid_channel_and_ctor_defaults",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "3");
    }

    /// `reverse/evidence/p0_transition_mask_vectors.json` `lut_and_polarity` (real `0x421911`
    /// LUT at `0x767060`, 17 920 entries verified against the integer reference, and the
    /// composed 4-pixel row for mask blue 0/64/128/255 with the source (220,200,180) over the
    /// destination (20,40,60)): the LUT samples through `mask_transition_alpha`'s raw term, and
    /// the composed pixels through the per-channel rule the renderer uses.
    #[test]
    fn mask_transition_normal_matches_kernel_edges_evidence() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_transition_mask_vectors_game.flat.tsv"
        ));
        let mask_flat = nested_u8(get(&evidence, "kernel_edges.t128_ta65_a256_op.mask"));
        let masks: Vec<[u8; 4]> = mask_flat
            .chunks_exact(4)
            .map(|m| [m[0], m[1], m[2], m[3]])
            .collect();
        for tag in [
            "t128_ta65_a256_op",
            "t128_ta65_a128_op",
            "t128_ta65_a256_op_alpha",
            "t128_ta65_a256_al",
            "t128_ta65_a128_al",
            "t192_ta65_a256_op",
        ] {
            let base = format!("kernel_edges.{tag}");
            let field = |name: &str| int(get(&evidence, &format!("{base}.params.{name}")));
            let (t, ta, la, pixel_alpha) = (
                field("progress") as i16,
                field("softness") as i16,
                field("layer_a") as i16,
                field("flag7e") == 1,
            );
            assert_eq!(
                get(&evidence, &format!("{base}.job")),
                if pixel_alpha { "\"0x68\"" } else { "\"0x66\"" }
            );
            let dst = nested_u8(get(&evidence, &format!("{base}.dst")));
            let src = nested_u8(get(&evidence, &format!("{base}.src")));
            let pixels = nested_u8(get(&evidence, &format!("{base}.pixels")));
            for (i, m) in masks.iter().enumerate() {
                let out = mask_transition_normal(
                    [dst[2], dst[1], dst[0], dst[3]],
                    [src[2], src[1], src[0], src[3]],
                    [m[2], m[1], m[0], m[3]],
                    t,
                    ta,
                    la,
                    pixel_alpha,
                )
                .unwrap();
                let expected = [
                    pixels[i * 4 + 2],
                    pixels[i * 4 + 1],
                    pixels[i * 4],
                    pixels[i * 4 + 3],
                ];
                assert_eq!(out, expected, "{tag} pixel {i}");
            }
        }
    }

    #[test]
    fn transition_mask_lut_and_pixels_match_0474() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_transition_mask_vectors.flat.tsv"
        ));
        assert_eq!(
            int(get(
                &evidence,
                "lut_and_polarity.total_lut_entries_verified"
            )),
            17920
        );
        // The LUT builder (`0x421911`) clamps only above: a negative raw stays negative in the
        // table (the row kernel `0x402f40` saturates it to 0..255 before its +1 instead).
        let raw = |m: i32, t: i32, ta: i32| -> i32 {
            if ta >= 256 {
                if m < 256 - t {
                    0
                } else {
                    256
                }
            } else {
                ((m * ta) / 2 + (ta / 2) * t - 128 * ta + t).min(255) + 1
            }
        };
        let lut = |m: i32, t: i32, ta: i32, la: i32| -> i32 { (raw(m, t, ta) * la) >> 8 };
        let dst = [20u8, 40, 60];
        let src = [220u8, 200, 180];
        let mask: [[u8; 3]; 4] = [[0, 0, 255], [64, 0, 191], [128, 0, 127], [255, 0, 0]];
        let mut exact = 0;
        let mut off_by_one = 0;
        for key in [
            "t128_ta0_a256",
            "t128_ta64_a256",
            "t128_ta128_a256",
            "t128_ta256_a256",
            "t64_ta64_a256",
            "t192_ta64_a256",
            "t128_ta64_a128",
        ] {
            let base = format!("lut_and_polarity.samples.{key}");
            let parts: Vec<i32> = key
                .trim_start_matches('t')
                .split("_")
                .map(|p| {
                    p.trim_start_matches("ta")
                        .trim_start_matches("a")
                        .parse()
                        .unwrap()
                })
                .collect();
            let (t, ta, la) = (parts[0], parts[1], parts[2]);
            let samples: Vec<i32> = get(&evidence, &format!("{base}.lut_samples_0_64_128_255"))
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|v| v.trim().parse().unwrap())
                .collect();
            for (i, m) in [0, 64, 128, 255].iter().enumerate() {
                assert_eq!(lut(*m, t, ta, la), samples[i], "{key} lut[{m}]");
            }
            let pixels: Vec<[u8; 4]> =
                nested_u8(get(&evidence, &format!("{base}.pixels_b_0_64_128_255")))
                    .chunks(4)
                    .map(|c| [c[0], c[1], c[2], c[3]])
                    .collect();
            for (i, m) in mask.iter().enumerate() {
                let mut out = [0u8; 4];
                let per_channel = la >= 256 && ta > 0 && ta < 256;
                if let Some(exact) = mask_transition_normal(
                    [dst[2], dst[1], dst[0], 255],
                    [src[2], src[1], src[0], 255],
                    [m[2], m[1], m[0], 255],
                    t as i16,
                    ta as i16,
                    la as i16,
                    false,
                ) {
                    out = [exact[2], exact[1], exact[0], exact[3]];
                } else {
                    for c in 0..3 {
                        let engine_byte = if per_channel { c } else { 0 };
                        let coverage = mul255(
                            255,
                            mask_transition_alpha(m[engine_byte], t as i16, ta as i16, la as i16),
                        );
                        out[c] = blend_channel_shader(dst[c], src[c], coverage, BlendMode::Normal);
                    }
                    out[3] = 255;
                }
                if out == pixels[i] {
                    exact += 1;
                } else {
                    let delta: Vec<i32> = (0..3)
                        .map(|c| i32::from(out[c]) - i32::from(pixels[i][c]))
                        .collect();
                    assert!(
                        delta.iter().all(|d| d.abs() <= 1),
                        "{key} pixel {i}: {out:?} vs {:?} ({delta:?})",
                        pixels[i]
                    );
                    off_by_one += 1;
                }
            }
        }
        assert!(
            exact >= 14,
            "most masked pixels are exact (exact={exact}, off_by_one={off_by_one})"
        );
        let per_pixel: Vec<[u8; 4]> = nested_u8(get(
            &evidence,
            "lut_and_polarity.samples.job_0x68_flag7e1_b_channel_only",
        ))
        .chunks(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
        for (i, m) in mask.iter().enumerate() {
            let exact = mask_transition_normal(
                [60, 40, 20, 255],
                [180, 200, 220, 255],
                [m[2], m[1], m[0], 255],
                128,
                64,
                256,
                true,
            )
            .unwrap();
            assert_eq!(
                [exact[2], exact[1], exact[0], exact[3]],
                per_pixel[i],
                "job 0x68 pixel {i}"
            );
        }
    }
}
