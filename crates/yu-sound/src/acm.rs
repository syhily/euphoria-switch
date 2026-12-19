#![allow(unsafe_code)]

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::convert;
#[cfg(windows)]
pub use windows::decode_acm_wave;
use yu_diag::Diag;

#[cfg(windows)]
use crate::decode::Codec;
use crate::decode::Pcm;
use crate::error::code;
use crate::error::{self};

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct WinFormat {
    pub w_format_tag: u16,
    pub n_channels: u16,
    pub n_samples_per_sec: u32,
    pub n_avg_bytes_per_sec: u32,
    pub n_block_align: u16,
    pub w_bits_per_sample: u16,
    pub cb_size: u16,
}

#[cfg(windows)]
impl WinFormat {
    pub const PCM_ZEROED: Self = Self {
        w_format_tag: 1,
        n_channels: 0,
        n_samples_per_sec: 0,
        n_avg_bytes_per_sec: 0,
        n_block_align: 0,
        w_bits_per_sample: 0,
        cb_size: 0,
    };

    pub fn to_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(18);
        out.extend_from_slice(&self.w_format_tag.to_le_bytes());
        out.extend_from_slice(&self.n_channels.to_le_bytes());
        out.extend_from_slice(&self.n_samples_per_sec.to_le_bytes());
        out.extend_from_slice(&self.n_avg_bytes_per_sec.to_le_bytes());
        out.extend_from_slice(&self.n_block_align.to_le_bytes());
        out.extend_from_slice(&self.w_bits_per_sample.to_le_bytes());
        out.extend_from_slice(&self.cb_size.to_le_bytes());
        out
    }
}

#[cfg(not(windows))]
pub fn decode_acm_wave(name: &[u8], _fmt: &[u8], _data: &[u8]) -> Result<Pcm, Diag> {
    Err(error::recoverable(
        code::DECODE_FAILED,
        format!(
            "non-PCM WAVE ({}) requires win32 ACM (the official 0x422e04 non-PCM branch); this platform has no MSACM32, aligned with the load-failure path",
            String::from_utf8_lossy(name)
        ),
    ))
}

#[cfg(not(windows))]
pub fn convert(_src: &[u8], _dst: &[u8], _data: &[u8]) -> Result<Vec<u8>, Diag> {
    Err(error::recoverable(
        code::DECODE_FAILED,
        "win32 ACM is available on Windows hosts only".to_string(),
    ))
}

#[cfg(windows)]
fn attach(name: &[u8], mut d: Diag) -> Diag {
    d.detail = format!("{}: {}", display(name), d.detail);
    d
}

#[cfg(windows)]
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

#[cfg(windows)]
fn build_pcm(name: &[u8], fmt: &WinFormat, out: &[u8]) -> Result<Pcm, Diag> {
    let channels = fmt.n_channels;
    let rate = fmt.n_samples_per_sec;
    let bits = fmt.w_bits_per_sample;
    if channels == 0 || rate == 0 {
        return Err(error::fatal(
            code::DECODE_FAILED,
            format!(
                "ACM suggested invalid format ({}): channels={channels} rate={rate}",
                display(name)
            ),
        ));
    }
    let bytes_per_sample = (bits / 8) as usize;
    if !matches!(bits, 8 | 16 | 24 | 32) || bytes_per_sample == 0 {
        return Err(error::recoverable(
            code::DECODE_FAILED,
            format!(
                "ACM suggested unsupported bit depth (not 8/16/24/32) ({}): bits={bits}",
                display(name)
            ),
        ));
    }
    let block = channels as usize * bytes_per_sample;
    let frames = out.len() / block;
    let mut samples = Vec::with_capacity(frames * channels as usize);
    for frame in 0..frames {
        for ch in 0..channels as usize {
            let at = frame * block + ch * bytes_per_sample;
            let v = match bits {
                8 => (i16::from(out[at]) - 128).wrapping_mul(257),
                16 => i16::from_le_bytes([out[at], out[at + 1]]),
                24 => {
                    let v = i32::from_le_bytes([out[at], out[at + 1], out[at + 2], 0]);
                    (v >> 8) as i16
                }
                _ => {
                    let v = i32::from_le_bytes([out[at], out[at + 1], out[at + 2], out[at + 3]]);
                    (v >> 16) as i16
                }
            };
            samples.push(v);
        }
    }
    Ok(Pcm {
        samples,
        channels,
        bits,
        sample_rate: rate,
        codec: Codec::Acm,
    })
}
