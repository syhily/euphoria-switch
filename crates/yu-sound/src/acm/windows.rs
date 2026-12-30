#![allow(unsafe_code)]

use std::ptr::null_mut;

use windows_sys::Win32::Media::Audio::ACM_FORMATSUGGESTF_WFORMATTAG;
use windows_sys::Win32::Media::Audio::ACM_STREAMOPENF_NONREALTIME;
use windows_sys::Win32::Media::Audio::ACMSTREAMHEADER;
use windows_sys::Win32::Media::Audio::HACMSTREAM;
use windows_sys::Win32::Media::Audio::acmFormatSuggest;
use windows_sys::Win32::Media::Audio::acmStreamClose;
use windows_sys::Win32::Media::Audio::acmStreamConvert;
use windows_sys::Win32::Media::Audio::acmStreamOpen;
use windows_sys::Win32::Media::Audio::acmStreamPrepareHeader;
use windows_sys::Win32::Media::Audio::acmStreamSize;
use windows_sys::Win32::Media::Audio::acmStreamUnprepareHeader;
use yu_diag::Diag;

use crate::acm::WinFormat;
use crate::acm::attach;
use crate::acm::build_pcm;
use crate::acm::display;
use crate::decode::Pcm;
use crate::error;
use crate::error::code;

const OFFICIAL_BUFFER_SLACK: usize = 0x400;

pub(crate) fn decode_acm_wave(name: &[u8], fmt_chunk: &[u8], data: &[u8]) -> Result<Pcm, Diag> {
    let src = src_format(fmt_chunk);
    let dst = suggest_pcm_format(&src, name)?;
    let out = convert(&src, &dst.to_bytes(), data).map_err(|d| attach(name, d))?;
    build_pcm(name, &dst, &out)
}

pub(crate) fn src_format(fmt_chunk: &[u8]) -> Vec<u8> {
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

pub(crate) fn suggest_pcm_format(src: &[u8], name: &[u8]) -> Result<WinFormat, Diag> {
    let mut dst = WinFormat::PCM_ZEROED;
    // SAFETY: src/dst point to valid WinFormat buffers of their declared byte sizes and driver handle is null for
    // system search.
    let rc = unsafe {
        acmFormatSuggest(
            null_mut(),
            src.as_ptr().cast_mut().cast(),
            std::ptr::from_mut(&mut dst).cast(),
            18,
            ACM_FORMATSUGGESTF_WFORMATTAG as u32,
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

pub(crate) fn convert(src: &[u8], dst: &[u8], data: &[u8]) -> Result<Vec<u8>, Diag> {
    let mut has: HACMSTREAM = null_mut();
    // SAFETY: src and dst format structs live through the call and has points to valid writable handle storage.
    let rc = unsafe {
        acmStreamOpen(
            &mut has,
            null_mut(),
            src.as_ptr().cast_mut().cast(),
            dst.as_ptr().cast_mut().cast(),
            null_mut(),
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
        // SAFETY: has was successfully opened by acmStreamOpen above and is closed exactly once here.
        let _ = acmStreamClose(has, 0);
    }
    result
}

fn stream_convert(has: HACMSTREAM, data: &[u8]) -> Result<Vec<u8>, Diag> {
    let mut out_size: u32 = 0;
    // SAFETY: has is a valid open ACM stream handle and out_size points to stack storage.
    let rc = unsafe { acmStreamSize(has, data.len() as u32, &mut out_size, 0) };
    if rc != 0 {
        return Err(error::recoverable(
            code::DECODE_FAILED,
            format!("acmStreamSize failed rc={rc}"),
        ));
    }
    let mut out = vec![0u8; out_size as usize + OFFICIAL_BUFFER_SLACK];
    // SAFETY: ACMSTREAMHEADER is plain integer, pointer and array storage, so all-zero bytes are valid.
    let mut header: ACMSTREAMHEADER = unsafe { std::mem::zeroed() };
    header.cbStruct = std::mem::size_of::<ACMSTREAMHEADER>() as u32;
    header.pbSrc = data.as_ptr() as *mut u8;
    header.cbSrcLength = data.len() as u32;
    header.pbDst = out.as_mut_ptr();
    header.cbDstLength = out.len() as u32;
    // SAFETY: header references non-null src/data and out buffers sized to cb_src_length/cb_dst_length for the stream
    // duration.
    let rc = unsafe { acmStreamPrepareHeader(has, &mut header, 0) };
    if rc != 0 {
        return Err(error::recoverable(
            code::DECODE_FAILED,
            format!("acmStreamPrepareHeader failed rc={rc}"),
        ));
    }
    // SAFETY: header remains prepared and both source and destination buffers stay alive and unmodified during
    // conversion.
    let rc = unsafe { acmStreamConvert(has, &mut header, 0) };
    let converted = if rc == 0 {
        let used = header.cbDstLengthUsed as usize;
        if used <= out.len() {
            out.truncate(used);
            Ok(out)
        } else {
            Err(error::recoverable(
                code::DECODE_FAILED,
                format!("acmStreamConvert output length invalid used={used} buf={}", out.len()),
            ))
        }
    } else {
        Err(error::recoverable(
            code::DECODE_FAILED,
            format!("acmStreamConvert failed rc={rc}"),
        ))
    };

    unsafe {
        // SAFETY: header was successfully prepared on this stream handle above and is unprepared once here.
        let _ = acmStreamUnprepareHeader(has, &mut header, 0);
    }
    converted
}
