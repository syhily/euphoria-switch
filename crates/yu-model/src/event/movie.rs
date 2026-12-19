use std::fmt;
use std::sync::Arc;

use yu_diag::Diag;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MovieInfo {
    pub frames: u32,

    pub width: u32,

    pub height: u32,

    pub fps: u32,

    pub has_alpha: bool,
}

pub struct NumberedCg<'a> {
    pub prefix: &'a [u8],
    pub names: &'a [Vec<u8>],
    pub suffix: &'a [u8],
    pub slot: u8,
    pub frame: u64,
    pub script: u32,
    pub pc: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MovieGeometry {
    pub x: f64,

    pub y: f64,

    pub sx: f64,

    pub sy: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct MovieFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovieAudioInfo {
    pub sample_rate: u32,

    pub channels: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MovieBackend {
    #[default]
    Auto,
    Builtin,
    External,
}

impl MovieBackend {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "builtin" => Ok(Self::Builtin),
            "external" => Ok(Self::External),
            other => Err(format!(
                "movie_backend accepts only auto|builtin|external, got `{other}`"
            )),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Builtin => "builtin",
            Self::External => "external",
        }
    }
}

#[derive(Clone)]
pub struct MovieHostFactory(Arc<dyn Fn() -> Box<dyn MovieHost>>);

impl MovieHostFactory {
    #[must_use]
    pub fn new(create: impl Fn() -> Box<dyn MovieHost> + 'static) -> Self {
        Self(Arc::new(create))
    }

    #[must_use]
    pub fn create(&self) -> Box<dyn MovieHost> {
        (self.0)()
    }
}

impl fmt::Debug for MovieHostFactory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MovieHostFactory")
    }
}

pub trait MovieHost {
    fn open(&mut self, file: &[u8], bytes: &[u8]) -> Result<(), Diag>;

    fn set_playing(&mut self, playing: bool) -> Result<(), Diag>;

    fn set_volume(&mut self, volume: i64);

    fn set_geometry(&mut self, geometry: MovieGeometry);

    fn is_playing(&mut self) -> bool {
        true
    }

    fn media_size(&mut self) -> Option<(u32, u32)> {
        None
    }

    fn frame(&mut self, _now_ms: u64) -> Option<MovieFrame<'_>> {
        None
    }

    fn take_frame(&mut self, now_ms: u64) -> Option<(u32, u32, Vec<u8>)> {
        let frame = self.frame(now_ms)?;
        Some((frame.width, frame.height, frame.rgba.to_vec()))
    }

    fn recycle_frame_buffer(&mut self, _rgba: Vec<u8>) {}

    fn audio_written_pts(&self) -> Option<f64> {
        None
    }

    fn set_av_clock(&mut self, _clock_ms: Option<u64>) {}

    fn take_audio(&mut self, _out: &mut Vec<i16>) -> Option<MovieAudioInfo> {
        None
    }

    fn take_audio_limited(&mut self, out: &mut Vec<i16>, _max_frames: usize) -> Option<MovieAudioInfo> {
        self.take_audio(out)
    }

    fn backend_label(&self) -> &'static str {
        "custom"
    }

    fn close(&mut self);
}
