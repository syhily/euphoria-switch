mod decode;
mod playback;
use std::rc::Rc;

use southstar_codecs::plmpeg::Frame as PlmFrame;
use southstar_codecs::plmpeg::Plm;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_model::event::MovieAudioInfo;
use yu_model::event::MovieFrame;
use yu_model::event::MovieGeometry;
use yu_model::event::MovieHost;
pub struct PlmMovieHost {
    pub(super) plm: Option<Plm>,

    pub(super) media: Option<(u32, u32)>,

    pub(super) frame_interval: f64,

    pub(super) playing: bool,

    pub(super) start_ms: Option<u64>,

    pub ended: bool,

    pub(super) volume: i64,

    pub(super) geometry: MovieGeometry,

    pub(super) rgba: Vec<u8>,

    pub(super) size: (u32, u32),

    pub(super) frame_time: Option<f64>,

    pub(super) has_audio: bool,

    pub(super) audio_rate: u32,

    pub(super) audio_time: f64,

    pub(super) audio_out: Vec<i16>,

    pub(super) audio_packets: u64,
}

impl Default for PlmMovieHost {
    fn default() -> Self {
        Self::new()
    }
}

impl PlmMovieHost {
    #[must_use]
    pub fn new() -> Self {
        Self {
            plm: None,
            media: None,
            frame_interval: 1.0 / 30.0,
            playing: false,
            start_ms: None,
            ended: false,
            volume: 256,
            geometry: MovieGeometry::default(),
            rgba: Vec::new(),
            size: (0, 0),
            frame_time: None,
            has_audio: false,
            audio_rate: 0,
            audio_time: 0.0,
            audio_out: Vec::new(),
            audio_packets: 0,
        }
    }

    #[must_use]
    pub fn has_audio(&self) -> bool {
        self.has_audio
    }

    #[must_use]
    pub fn audio_rate(&self) -> u32 {
        self.audio_rate
    }

    #[must_use]
    pub fn audio_packets(&self) -> u64 {
        self.audio_packets
    }

    #[must_use]
    pub fn pending_audio_samples(&self) -> usize {
        self.audio_out.len()
    }

    #[must_use]
    pub fn media_size(&self) -> Option<(u32, u32)> {
        self.media
    }

    #[must_use]
    pub fn frame_shared(&self) -> Option<(u32, u32, Rc<Vec<u8>>)> {
        let frame = self.current()?;
        Some((frame.width, frame.height, Rc::new(frame.rgba.to_vec())))
    }
}
