use super::LayerId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextureRef {
    Asset(Vec<u8>),

    SolidBlack1x1,

    Offscreen(LayerId),

    Snapshot(CopyId),

    Movie { asset: Vec<u8>, frame: u32 },

    None,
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
