#![allow(unsafe_code)]

use yu_diag::Diag;

#[cfg(windows)]
use crate::decode::Codec;
use crate::decode::Pcm;
use crate::error::{self, code};

#[cfg(windows)]
pub use imp::{convert, decode_acm_wave};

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

#[cfg(windows)]
mod imp {

    use std::os::raw::c_void;

    use yu_diag::Diag;

    use super::{attach, build_pcm, display, Pcm, WinFormat};
    use crate::error::{self, code};

    const ACM_FORMATSUGGESTF_WFORMATTAG: u32 = 0x0001_0000;

    const ACM_STREAMOPENF_NONREALTIME: u32 = 0x0000_0004;

    const OFFICIAL_BUFFER_SLACK: usize = 0x400;

    type Mmresult = u32;
    type Hacmstream = *mut c_void;

    pub fn decode_acm_wave(name: &[u8], fmt_chunk: &[u8], data: &[u8]) -> Result<Pcm, Diag> {
        let src = src_format(fmt_chunk);
        let dst = suggest_pcm_format(&src, name)?;
        let out = convert(&src, &dst.to_bytes(), data).map_err(|d| attach(name, d))?;
        build_pcm(name, &dst, &out)
    }

    #[repr(C)]
    struct AcmStreamHeader {
        cb_struct: u32,
        fdw_status: u32,
        dw_user: usize,
        pb_src: *mut u8,
        cb_src_length: u32,
        cb_src_length_used: u32,
        dw_src_user: usize,
        pb_dst: *mut u8,
        cb_dst_length: u32,
        cb_dst_length_used: u32,
        dw_dst_user: usize,
        dw_reserved_driver: [usize; 10],
    }

    #[link(name = "msacm32")]
    extern "system" {
        fn acmFormatSuggest(
            had: Hacmstream,
            pwfx_src: *const c_void,
            pwfx_dst: *mut c_void,
            cbwfx: u32,
            fdw_suggest: u32,
        ) -> Mmresult;
        fn acmStreamOpen(
            phas: *mut Hacmstream,
            had: Hacmstream,
            pwfx_src: *const c_void,
            pwfx_dst: *const c_void,
            pwfltr: *const c_void,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> Mmresult;
        fn acmStreamSize(
            has: Hacmstream,
            cb_input: u32,
            pdw_output_byte_size: *mut u32,
            fdw_size: u32,
        ) -> Mmresult;
        fn acmStreamPrepareHeader(
            has: Hacmstream,
            pash: *mut AcmStreamHeader,
            fdw_prepare: u32,
        ) -> Mmresult;
        fn acmStreamConvert(
            has: Hacmstream,
            pash: *mut AcmStreamHeader,
            fdw_convert: u32,
        ) -> Mmresult;
        fn acmStreamUnprepareHeader(
            has: Hacmstream,
            pash: *mut AcmStreamHeader,
            fdw_unprepare: u32,
        ) -> Mmresult;
        fn acmStreamClose(has: Hacmstream, fdw_close: u32) -> Mmresult;
    }

    pub fn src_format(fmt_chunk: &[u8]) -> Vec<u8> {
        let mut buf = vec![0u8; fmt_chunk.len().max(18)];
        buf[..fmt_chunk.len()].copy_from_slice(fmt_chunk);
        if buf.len() >= 18 {
            let cb_size = u16::from_le_bytes([buf[16], buf[17]]);
            if cb_size == 0 {
                buf[16..18].copy_from_slice(&18u16.to_le_bytes());
            }
        }
        buf
    }

    pub fn suggest_pcm_format(src: &[u8], name: &[u8]) -> Result<WinFormat, Diag> {
        let mut dst = WinFormat::PCM_ZEROED;
        let rc = unsafe {
            acmFormatSuggest(
                std::ptr::null_mut(),
                src.as_ptr().cast(),
                std::ptr::addr_of_mut!(dst).cast(),
                18,
                ACM_FORMATSUGGESTF_WFORMATTAG,
            )
        };
        if rc != 0 {
            return Err(error::recoverable(
                code::DECODE_FAILED,
                format!(
                    "acmFormatSuggest failed rc={rc} (same shape as official -0x27d8): {}",
                    display(name)
                ),
            ));
        }
        Ok(dst)
    }

    pub fn convert(src: &[u8], dst: &[u8], data: &[u8]) -> Result<Vec<u8>, Diag> {
        let mut has: Hacmstream = std::ptr::null_mut();
        let rc = unsafe {
            acmStreamOpen(
                &mut has,
                std::ptr::null_mut(),
                src.as_ptr().cast(),
                dst.as_ptr().cast(),
                std::ptr::null(),
                0,
                0,
                ACM_STREAMOPENF_NONREALTIME,
            )
        };
        if rc != 0 {
            return Err(error::recoverable(
                code::DECODE_FAILED,
                format!("acmStreamOpen failed rc={rc}"),
            ));
        }
        let result = stream_convert(has, data);

        unsafe {
            let _ = acmStreamClose(has, 0);
        }
        result
    }

    fn stream_convert(has: Hacmstream, data: &[u8]) -> Result<Vec<u8>, Diag> {
        let mut out_size: u32 = 0;
        let rc = unsafe { acmStreamSize(has, data.len() as u32, &mut out_size, 0) };
        if rc != 0 {
            return Err(error::recoverable(
                code::DECODE_FAILED,
                format!("acmStreamSize failed rc={rc}"),
            ));
        }
        let mut out = vec![0u8; out_size as usize + OFFICIAL_BUFFER_SLACK];
        let mut header = AcmStreamHeader {
            cb_struct: std::mem::size_of::<AcmStreamHeader>() as u32,
            fdw_status: 0,
            dw_user: 0,
            pb_src: data.as_ptr() as *mut u8,
            cb_src_length: data.len() as u32,
            cb_src_length_used: 0,
            dw_src_user: 0,
            pb_dst: out.as_mut_ptr(),
            cb_dst_length: out.len() as u32,
            cb_dst_length_used: 0,
            dw_dst_user: 0,
            dw_reserved_driver: [0; 10],
        };
        let rc = unsafe { acmStreamPrepareHeader(has, &mut header, 0) };
        if rc != 0 {
            return Err(error::recoverable(
                code::DECODE_FAILED,
                format!("acmStreamPrepareHeader failed rc={rc}"),
            ));
        }
        let rc = unsafe { acmStreamConvert(has, &mut header, 0) };
        let converted = if rc == 0 {
            let used = header.cb_dst_length_used as usize;
            if used <= out.len() {
                out.truncate(used);
                Ok(out)
            } else {
                Err(error::recoverable(
                    code::DECODE_FAILED,
                    format!(
                        "acmStreamConvert output length invalid used={used} buf={}",
                        out.len()
                    ),
                ))
            }
        } else {
            Err(error::recoverable(
                code::DECODE_FAILED,
                format!("acmStreamConvert failed rc={rc}"),
            ))
        };

        unsafe {
            let _ = acmStreamUnprepareHeader(has, &mut header, 0);
        }
        converted
    }
}
