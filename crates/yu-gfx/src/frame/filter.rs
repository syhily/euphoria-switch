#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterMode {
    Point,
    Linear,
    Anisotropic,
}

impl FilterMode {
    pub fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Point,
            1 => Self::Linear,
            2 => Self::Anisotropic,
            _ => return None,
        })
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Linear => "linear",
            Self::Anisotropic => "anisotropic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MipFilter {
    None,
    Point,
    Linear,
    Anisotropic,
}

impl MipFilter {
    pub fn from_code(code: i8) -> Option<Self> {
        Some(match code {
            -1 => Self::None,
            0 => Self::Point,
            1 => Self::Linear,
            2 => Self::Anisotropic,
            _ => return None,
        })
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Point => "point",
            Self::Linear => "linear",
            Self::Anisotropic => "anisotropic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterSource {
    EngineSettings,

    Placeholder,
}

impl FilterSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EngineSettings => "engine_settings",
            Self::Placeholder => "placeholder",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureFilter {
    pub mag: FilterMode,
    pub min: FilterMode,
    pub mip: MipFilter,
    pub source: FilterSource,
}

impl TextureFilter {
    pub const fn engine_settings(mag: FilterMode, min: FilterMode, mip: MipFilter) -> Self {
        Self {
            mag,
            min,
            mip,
            source: FilterSource::EngineSettings,
        }
    }

    pub const fn unknown() -> Self {
        Self {
            mag: FilterMode::Point,
            min: FilterMode::Point,
            mip: MipFilter::None,
            source: FilterSource::Placeholder,
        }
    }
}
