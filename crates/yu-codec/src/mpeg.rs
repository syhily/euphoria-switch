mod audio;
mod bits;
mod buffer;
mod demux;
mod feed;
mod video;

use std::io::Read;
use std::io::Seek;

use crate::mpeg::audio::Decoder as AudioDecoder;
use crate::mpeg::audio::MAX_SAMPLES_PER_FRAME;
use crate::mpeg::audio::frame_length;
use crate::mpeg::audio::probe_sample_rate;
use crate::mpeg::buffer::BitBuffer;
use crate::mpeg::demux::Demux;
use crate::mpeg::demux::PACKET_VIDEO;
use crate::mpeg::feed::Feed;
use crate::mpeg::feed::VideoTrack;
pub use crate::mpeg::video::Frame;
pub use crate::mpeg::video::Plane;
use crate::mpeg::video::Video;

const FREE_FORMAT_PROBE_BYTES: usize = 2304;

const PRIME_PULL_LIMIT: usize = 512;

pub struct AudioFrame<'a> {
    pub time: f64,

    pub sample_rate: u32,

    pub channels: u32,

    pub samples: usize,

    pub interleaved: &'a [f32],
}

pub struct Decoder {
    feed: Feed,

    video: Option<Box<Video>>,

    audio: AudioDecoder,

    pcm: [f32; MAX_SAMPLES_PER_FRAME],

    audio_sample_rate: u32,

    audio_samples_decoded: u64,

    decoders_ready: bool,
}

impl Decoder {
    pub fn with_bytes(bytes: Vec<u8>) -> Decoder {
        Decoder::build(Demux::new(BitBuffer::with_memory(bytes)))
    }

    pub fn with_reader(reader: impl Read + Seek + 'static, len: u64) -> Decoder {
        Decoder::build(Demux::new(BitBuffer::with_reader(reader, len)))
    }

    fn build(demux: Demux) -> Decoder {
        Decoder {
            feed: Feed {
                demux,
                video_stream: None,
                audio_stream: None,
                video_buffer: BitBuffer::ring(),
                audio_es: Vec::new(),
            },
            video: None,
            audio: AudioDecoder::new(),
            pcm: [0.0; MAX_SAMPLES_PER_FRAME],
            audio_sample_rate: 0,
            audio_samples_decoded: 0,
            decoders_ready: false,
        }
    }

    fn prepare_decoders(&mut self) -> bool {
        if self.decoders_ready {
            return true;
        }
        if !self.feed.demux.has_headers() {
            return false;
        }
        if self.feed.demux.num_video_streams() > 0 {
            self.feed.video_stream = Some(PACKET_VIDEO);
            if self.video.is_none() {
                self.feed.video_buffer = BitBuffer::ring();
                let video = Video::new(&mut VideoTrack::new(&mut self.feed));
                self.video = Some(Box::new(video));
            }
        }
        self.decoders_ready = true;
        true
    }

    fn has_audio_streams(&mut self) -> bool {
        self.feed.demux.num_audio_streams() > 0 || self.feed.audio_stream.is_some()
    }

    pub fn has_audio(&mut self) -> bool {
        self.prepare_decoders() && self.has_audio_streams()
    }

    pub fn sample_rate(&mut self) -> u32 {
        if self.audio_sample_rate == 0 {
            self.prime_audio();
        }
        self.audio_sample_rate
    }

    fn prime_audio(&mut self) {
        if !self.prepare_decoders() {
            return;
        }
        if !self.has_audio_streams() {
            return;
        }
        for _ in 0..PRIME_PULL_LIMIT {
            if let Some(rate) = probe_sample_rate(&self.feed.audio_es) {
                self.audio_sample_rate = rate;
                return;
            }
            if !self.feed.read_packets(None) {
                return;
            }
        }
    }

    fn video_header(&mut self) -> Option<&Video> {
        if !self.prepare_decoders() {
            return None;
        }
        let video = self.video.as_mut()?;
        if video.has_header(&mut VideoTrack::new(&mut self.feed)) {
            Some(video)
        } else {
            None
        }
    }

    pub fn width(&mut self) -> i32 {
        self.video_header().map_or(0, Video::width)
    }

    pub fn height(&mut self) -> i32 {
        self.video_header().map_or(0, Video::height)
    }

    pub fn framerate(&mut self) -> f64 {
        self.video_header().map_or(0.0, Video::framerate)
    }

    pub fn demux_ended(&self) -> bool {
        self.feed.demux.has_ended()
    }

    pub fn source_failed(&self) -> bool {
        self.feed.demux.has_io_error()
    }

    pub fn resident_bytes(&self) -> usize {
        self.feed.demux.buffer_capacity()
            + self.feed.video_buffer.capacity()
            + self.feed.audio_es.len()
            + self.video.as_ref().map_or(0, |video| video.resident_bytes())
            + self.audio.resident_bytes()
    }

    pub fn duration(&mut self) -> f64 {
        self.feed.demux.duration(PACKET_VIDEO)
    }

    pub fn rewind(&mut self) {
        if let Some(video) = self.video.as_mut() {
            video.rewind();
            self.feed.video_buffer.rewind();
        }
        self.audio = AudioDecoder::new();
        self.feed.audio_es.clear();
        self.audio_sample_rate = 0;
        self.audio_samples_decoded = 0;
        self.feed.demux.rewind();
    }

    pub fn decode_video(&mut self) -> Option<Frame<'_>> {
        if !self.prepare_decoders() || self.feed.video_stream.is_none() {
            return None;
        }
        let video = self.video.as_mut()?;
        let (base, time) = video.decode(&mut VideoTrack::new(&mut self.feed))?;
        Some(self.video.as_deref()?.frame(base, time))
    }

    pub fn decode_audio(&mut self) -> Option<AudioFrame<'_>> {
        if !self.prepare_decoders() || !self.has_audio_streams() {
            return None;
        }
        loop {
            match frame_length(&self.feed.audio_es) {
                Some((offset, len)) => {
                    if offset > 0 {
                        self.feed.audio_es.drain(..offset);
                    }
                    let requested = self.feed.audio_stream;
                    while self.feed.audio_es.len() < len && self.feed.read_packets(requested) {}
                    if self.feed.audio_es.len() < len {
                        return None;
                    }
                }
                None => {
                    let ready = self.feed.audio_es.len() >= FREE_FORMAT_PROBE_BYTES || self.feed.demux.has_ended();
                    if !ready {
                        let requested = self.feed.audio_stream;
                        self.feed.read_packets(requested);
                        frame_length(&self.feed.audio_es)?;
                        continue;
                    }
                }
            }
            let decoded = self.audio.decode_frame(&self.feed.audio_es, &mut self.pcm);
            if decoded.consumed == 0 {
                return None;
            }
            self.feed.audio_es.drain(..decoded.consumed);
            if decoded.samples == 0 {
                continue;
            }
            let time = self.audio_samples_decoded as f64 / f64::from(decoded.sample_rate);
            self.audio_sample_rate = decoded.sample_rate;
            self.audio_samples_decoded += decoded.samples as u64;
            return Some(AudioFrame {
                time,
                sample_rate: decoded.sample_rate,
                channels: decoded.channels,
                samples: decoded.samples,
                interleaved: &self.pcm[..decoded.samples * decoded.channels as usize],
            });
        }
    }
}
