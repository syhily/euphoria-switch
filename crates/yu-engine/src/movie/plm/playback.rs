use southstar_codecs::plmpeg::Plm;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_format::movie::mpeg::MPEG_AUDIO_LAYER_III;
use yu_format::movie::mpeg::audio_elementary_stream;
use yu_format::movie::mpeg::audio_stream_layer;
use yu_model::event::MovieAudioInfo;
use yu_model::event::MovieFrame;
use yu_model::event::MovieGeometry;
use yu_model::event::MovieHost;

use crate::movie::plm::PlmMovieHost;
use crate::movie::plm::mp3::Mp3Track;

impl MovieHost for PlmMovieHost {
    fn open(&mut self, file: &[u8], bytes: &[u8]) -> Result<(), Diag> {
        self.open_owned(file, bytes.to_vec())
    }

    fn open_owned(&mut self, _file: &[u8], bytes: Vec<u8>) -> Result<(), Diag> {
        let mp3 = audio_stream_layer(&bytes)
            .filter(|&layer| layer == MPEG_AUDIO_LAYER_III)
            .and_then(|_| audio_elementary_stream(&bytes))
            .map(Mp3Track::new);
        self.source_bytes = bytes.len();
        let mut plm = Plm::new(bytes);
        let (w, h) = (plm.width(), plm.height());
        if w <= 0 || h <= 0 {
            self.source_bytes = 0;
            return Err(Diag::recoverable("movie.decode", Boundary::Data).with_detail(
                "movie container/bitstream has no decodable MPEG-1 video stream (pl_mpeg supports only MPEG-1 \
                 program streams)"
                    .to_string(),
            ));
        }
        let rate = plm.framerate();
        self.frame_interval = if rate > 0.0 { 1.0 / rate } else { 1.0 / 30.0 };

        let audio_streams = plm.num_audio_streams();
        let audio_rate = if audio_streams > 0 {
            plm.samplerate().max(0) as u32
        } else {
            0
        };
        if mp3.is_some() {
            plm.set_audio_enabled(false);
        }
        self.mp3 = mp3;
        self.has_audio = audio_rate > 0 || self.mp3.is_some();
        self.audio_rate = audio_rate;
        self.audio_time = 0.0;
        self.audio_out.clear();
        self.audio_packets = 0;
        self.media = Some((w as u32, h as u32));
        self.size = (0, 0);
        self.rgba.clear();
        self.frame_time = None;
        self.ended = false;
        self.playing = false;
        self.start_ms = None;
        self.plm = Some(plm);
        Ok(())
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
            if self.plm.is_some() || self.mp3.is_some() {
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
        PlmMovieHost::resident_bytes(self)
    }

    fn close(&mut self) {
        self.plm = None;
        self.mp3 = None;
        self.source_bytes = 0;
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
        self.mp3 = None;
    }
}
