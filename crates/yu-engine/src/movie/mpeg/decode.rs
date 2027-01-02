use yu_codec::mpeg::Decoder;
use yu_codec::mpeg::Frame;
use yu_model::event::MovieFrame;

use crate::movie::mpeg::MpegMovieHost;

const AUDIO_PACKET_BUDGET: u32 = 32;

const AUDIO_LEAD_SECONDS: f64 = 0.20;

impl MpegMovieHost {
    fn convert_frame(&mut self, frame: &Frame<'_>) {
        let (w, h) = (frame.width, frame.height);
        if w == 0 || h == 0 {
            return;
        }
        if self.size != (w as u32, h as u32) || self.rgba.len() != w * h * 4 {
            self.size = (w as u32, h as u32);
            self.rgba.resize(w * h * 4, 0);
        }
        let chroma_w = frame.cr.width;
        let chroma_h = frame.cr.height;
        for y in 0..h {
            let row = y * w;
            let cy = if chroma_h == 0 {
                0
            } else {
                (y * chroma_h / h).min(chroma_h - 1)
            };
            for x in 0..w {
                let cx = if chroma_w == 0 {
                    0
                } else {
                    (x * chroma_w / w).min(chroma_w - 1)
                };
                let luma = frame.y.data[row + x] as i32;
                let cb = frame.cb.data[cy * chroma_w + cx] as i32 - 128;
                let cr = frame.cr.data[cy * chroma_w + cx] as i32 - 128;
                let c = (luma - 16).max(0);
                let r = ((298 * c + 409 * cr + 128) >> 8).clamp(0, 255) as u8;
                let g = ((298 * c - 100 * cb - 208 * cr + 128) >> 8).clamp(0, 255) as u8;
                let b = ((298 * c + 516 * cb + 128) >> 8).clamp(0, 255) as u8;
                let o = (row + x) * 4;
                self.rgba[o] = r;
                self.rgba[o + 1] = g;
                self.rgba[o + 2] = b;
                self.rgba[o + 3] = 255;
            }
        }
    }

    pub(super) fn current(&self) -> Option<MovieFrame<'_>> {
        let (w, h) = self.size;
        if w == 0 || h == 0 || self.rgba.is_empty() {
            return None;
        }
        Some(MovieFrame {
            width: w,
            height: h,
            rgba: &self.rgba,
        })
    }

    pub(super) fn advance_to(&mut self, target: f64, budget: u32) {
        let Some(mut decoder) = self.decoder.take() else {
            return;
        };

        let rate = decoder.framerate();
        if rate > 0.0 {
            self.frame_interval = 1.0 / rate;
        }
        let mut used = 0u32;
        while used < budget {
            if let Some(time) = self.frame_time
                && time + self.frame_interval > target
            {
                break;
            }
            match decoder.decode_video() {
                Some(frame) => {
                    let time = frame.time;
                    self.convert_frame(&frame);
                    self.frame_time = Some(time);
                    used += 1;
                }
                None => {
                    self.ended = true;
                    break;
                }
            }
        }
        if self.ended && !self.has_audio {
            return;
        }
        self.decoder = Some(decoder);
    }

    pub(super) fn pump_audio(&mut self, target: f64) {
        if !self.has_audio {
            return;
        }
        if self.audio_rate == 0 {
            self.audio_rate = self.decoder.as_mut().map_or(0, Decoder::sample_rate);
            if self.audio_rate == 0 {
                return;
            }
        }
        let Some(mut decoder) = self.decoder.take() else {
            return;
        };
        let mut packets = 0u32;
        let mut drained = false;
        while packets < AUDIO_PACKET_BUDGET && self.audio_time <= target + AUDIO_LEAD_SECONDS {
            let Some(frame) = decoder.decode_audio() else {
                drained = true;
                break;
            };
            self.audio_rate = frame.sample_rate;
            self.audio_out.reserve(frame.interleaved.len());
            push_interleaved(frame.interleaved, frame.channels as usize, &mut self.audio_out);
            self.audio_time = frame.time + frame.samples as f64 / f64::from(frame.sample_rate);
            packets += 1;
        }
        self.audio_packets += u64::from(packets);
        if drained && self.ended {
            return;
        }
        self.decoder = Some(decoder);
    }
}

fn push_interleaved(samples: &[f32], channels: usize, out: &mut Vec<i16>) {
    for frame in samples.chunks_exact(channels.max(1)) {
        let left = frame[0];
        let right = frame.get(1).copied().unwrap_or(left);
        out.push((left * 32767.0) as i16);
        out.push((right * 32767.0) as i16);
    }
}
