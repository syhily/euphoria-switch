use yu_codec::mpeg::Decoder;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_format::source::ReadSeek;
use yu_model::event::MovieAudioInfo;
use yu_model::event::MovieFrame;
use yu_model::event::MovieGeometry;
use yu_model::event::MovieHost;

use crate::movie::mpeg::MpegMovieHost;

impl MovieHost for MpegMovieHost {
    fn open(&mut self, file: &[u8], bytes: &[u8]) -> Result<(), Diag> {
        self.open_owned(file, bytes.to_vec())
    }

    fn open_owned(&mut self, file: &[u8], bytes: Vec<u8>) -> Result<(), Diag> {
        self.start(file, Decoder::with_bytes(bytes))
    }

    fn open_reader(&mut self, file: &[u8], reader: Box<dyn ReadSeek>, len: u64) -> Result<(), Diag> {
        self.start(file, Decoder::with_reader(reader, len))
    }

    fn set_playing(&mut self, playing: bool) -> Result<(), Diag> {
        if playing == self.playing {
            return Ok(());
        }
        self.playing = playing;

        if playing {
            if self.start_ms.is_none() {
                self.start_ms = None;
            }
        } else {
            self.start_ms = None;
        }
        Ok(())
    }

    fn set_volume(&mut self, volume: i64) {
        self.volume = volume;
    }

    fn set_geometry(&mut self, geometry: MovieGeometry) {
        self.geometry = geometry;
    }

    fn is_playing(&mut self) -> bool {
        self.playing && !self.ended
    }

    fn frame(&mut self, now_ms: u64) -> Option<MovieFrame<'_>> {
        if self.playing {
            let start = *self.start_ms.get_or_insert(now_ms);
            let target = now_ms.saturating_sub(start) as f64 / 1000.0;
            if !self.ended {
                self.advance_to(target, 4);
            }
            if self.decoder.is_some() {
                self.pump_audio(target);
            }
        }
        self.current()
    }

    fn take_audio(&mut self, out: &mut Vec<i16>) -> Option<MovieAudioInfo> {
        self.take_audio_limited(out, usize::MAX)
    }

    fn take_audio_limited(&mut self, out: &mut Vec<i16>, max_frames: usize) -> Option<MovieAudioInfo> {
        if !self.has_audio || self.audio_rate == 0 {
            return None;
        }

        let channels = 2usize;
        let frames = self.audio_out.len() / channels;
        let take = max_frames.min(frames);
        if take > 0 {
            let samples = take * channels;
            out.extend_from_slice(&self.audio_out[..samples]);
            self.audio_out.drain(..samples);
        }
        Some(MovieAudioInfo {
            sample_rate: self.audio_rate,
            channels: 2,
        })
    }

    fn backend_label(&self) -> &'static str {
        "builtin"
    }

    fn resident_bytes(&self) -> usize {
        MpegMovieHost::resident_bytes(self)
    }

    fn close(&mut self) {
        self.decoder = None;
        self.media = None;
        self.rgba.clear();
        self.size = (0, 0);
        self.frame_time = None;
        self.playing = false;
        self.ended = false;
        self.start_ms = None;
        self.has_audio = false;
        self.audio_rate = 0;
        self.audio_time = 0.0;
        self.audio_out.clear();
        self.audio_packets = 0;
    }
}

impl MpegMovieHost {
    fn start(&mut self, _file: &[u8], mut decoder: Decoder) -> Result<(), Diag> {
        let (width, height) = (decoder.width(), decoder.height());
        if width <= 0 || height <= 0 {
            let detail = if decoder.source_failed() {
                "movie source read failed before the first sequence header".to_string()
            } else {
                "movie container/bitstream has no decodable MPEG-1 video stream (the built-in decoder supports only \
                 MPEG-1 program streams)"
                    .to_string()
            };
            return Err(Diag::recoverable("movie.decode", Boundary::Data).with_detail(detail));
        }
        let rate = decoder.framerate();
        self.frame_interval = if rate > 0.0 { 1.0 / rate } else { 1.0 / 30.0 };
        self.has_audio = decoder.has_audio();
        self.audio_rate = decoder.sample_rate();
        self.audio_time = 0.0;
        self.audio_out.clear();
        self.audio_packets = 0;
        self.media = Some((width as u32, height as u32));
        self.size = (0, 0);
        self.rgba.clear();
        self.frame_time = None;
        self.ended = false;
        self.playing = false;
        self.start_ms = None;
        self.decoder = Some(decoder);
        Ok(())
    }
}
