mod ogg;
mod opus;
mod wav;
use std::io::Cursor;

use ogg::decode_ogg;
use opus::decode_opus;
use wav::decode_wav;
use yu_diag::Diag;

use crate::error::code;
use crate::error::{self};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Wav = 0,
    Ogg = 1,
    Acm = 2,
}

impl Codec {
    pub const fn value(self) -> i64 {
        self as i64
    }
}

#[derive(Clone, Debug)]
pub struct Pcm {
    pub samples: Vec<i16>,
    pub channels: u16,
    pub bits: u16,
    pub sample_rate: u32,
    pub codec: Codec,
}

impl Pcm {
    pub fn frames(&self) -> u64 {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() as u64 / u64::from(self.channels)
        }
    }

    pub fn total_ms(&self) -> i64 {
        if self.sample_rate == 0 {
            return 0;
        }
        let frames = self.frames() as u128;
        let ms = (frames * 1000 + u128::from(self.sample_rate) / 2) / u128::from(self.sample_rate);
        ms as i64
    }
}

fn wav_chunk(bytes: &[u8], want: &[u8; 4]) -> Option<(usize, usize)> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut off = 12usize;
    while off + 8 <= bytes.len() {
        let id = &bytes[off..off + 4];
        let size = u32::from_le_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]) as usize;
        let data = off + 8;
        if id == want && data + size <= bytes.len() {
            return Some((data, size));
        }

        if size == 0 && id != want {
            off += 8;
        } else {
            off = data.saturating_add(size).saturating_add(size & 1);
        }
    }
    None
}

fn scale_to_i16(v: f64) -> i16 {
    let clamped = v.clamp(-1.0, 1.0);
    (clamped * 32767.0).round() as i16
}

fn display(bytes: &[u8]) -> String {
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

pub fn decode(name: &[u8], bytes: &[u8]) -> Result<Pcm, Diag> {
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return decode_ogg(name, bytes);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return decode_wav(name, bytes);
    }
    Err(error::recoverable(
        code::DECODE_FAILED,
        format!(
            "unrecognized audio container ({} bytes; only OGG/RIFF WAVE are evidenced)",
            bytes.len()
        ),
    ))
}
