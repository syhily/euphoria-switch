mod decode;
mod playback;

use yu_codec::mpeg::Decoder;
use yu_model::event::MovieGeometry;

pub struct MpegMovieHost {
    decoder: Option<Decoder>,
    media: Option<(u32, u32)>,
    frame_interval: f64,
    playing: bool,
    start_ms: Option<u64>,
    pub ended: bool,
    volume: i64,
    geometry: MovieGeometry,
    rgba: Vec<u8>,
    size: (u32, u32),
    frame_time: Option<f64>,
    has_audio: bool,
    audio_rate: u32,
    audio_time: f64,
    audio_out: Vec<i16>,
    audio_packets: u64,
}

impl Default for MpegMovieHost {
    fn default() -> Self {
        Self::new()
    }
}

impl MpegMovieHost {
    #[must_use]
    pub fn new() -> Self {
        Self {
            decoder: None,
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
    pub fn resident_bytes(&self) -> usize {
        self.rgba.len() + self.decoder.as_ref().map_or(0, Decoder::resident_bytes)
    }

    #[must_use]
    pub fn holds_source(&self) -> bool {
        self.decoder.is_some()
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
    pub fn media_size(&self) -> Option<(u32, u32)> {
        self.media
    }
}
