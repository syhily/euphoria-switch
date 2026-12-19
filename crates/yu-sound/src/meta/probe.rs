use yu_diag::Diag;

use crate::decode::Codec;
use crate::error;
use crate::error::code;
use crate::meta::AudioMeta;
use crate::meta::display;
use crate::meta::ogg_is_opus;
use crate::meta::ogg_scan;
use crate::meta::wav_chunk;

pub fn probe(name: &[u8], bytes: &[u8]) -> Result<AudioMeta, Diag> {
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        if ogg_is_opus(bytes) {
            return probe_opus(name, bytes);
        }
        return probe_ogg(name, bytes);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return probe_wav(name, bytes);
    }
    Err(error::recoverable(
        code::DECODE_FAILED,
        format!(
            "unrecognized audio container ({} bytes; only OGG/RIFF WAVE are evidenced)",
            bytes.len()
        ),
    ))
}

pub(super) fn probe_opus(name: &[u8], bytes: &[u8]) -> Result<AudioMeta, Diag> {
    let fail = |detail: String| {
        error::recoverable(
            code::DECODE_FAILED,
            format!("Ogg Opus header parse failed ({}): {detail}", display(name)),
        )
    };
    let page = ogg_scan(bytes).ok_or_else(|| fail("incomplete page chain".to_string()))?;
    let payload = page
        .first_payload
        .ok_or_else(|| fail("missing first page payload".to_string()))?;

    if payload.len() < 19 || &payload[..8] != b"OpusHead" {
        return Err(fail("first packet is not OpusHead".to_string()));
    }
    let channels = u16::from(payload[9]);
    let pre_skip = u64::from(u16::from_le_bytes([payload[10], payload[11]]));
    if channels == 0 {
        return Err(error::fatal(
            code::DECODE_FAILED,
            format!("invalid Ogg Opus header ({}): channels=0", display(name)),
        ));
    }
    Ok(AudioMeta {
        codec: Codec::Ogg,
        channels,
        bits: 16,

        sample_rate: 48_000,
        total_frames: page.total_frames.map(|granule| granule.saturating_sub(pre_skip)),
    })
}

pub(super) fn probe_ogg(name: &[u8], bytes: &[u8]) -> Result<AudioMeta, Diag> {
    let fail = |detail: String| {
        error::recoverable(
            code::DECODE_FAILED,
            format!("OGG header parse failed ({}): {detail}", display(name)),
        )
    };
    let page = ogg_scan(bytes).ok_or_else(|| fail("incomplete page chain".to_string()))?;
    let payload = page
        .first_payload
        .ok_or_else(|| fail("missing first page payload".to_string()))?;

    if payload.len() < 16 || payload[0] != 0x01 || &payload[1..7] != b"vorbis" {
        return Err(fail("first packet is not the Vorbis ident header".to_string()));
    }
    let channels = u16::from(payload[11]);
    let sample_rate = u32::from_le_bytes([payload[12], payload[13], payload[14], payload[15]]);
    if channels == 0 || sample_rate == 0 {
        return Err(error::fatal(
            code::DECODE_FAILED,
            format!(
                "invalid OGG header ({}): channels={channels} rate={sample_rate}",
                display(name)
            ),
        ));
    }

    Ok(AudioMeta {
        codec: Codec::Ogg,
        channels,

        bits: 16,
        sample_rate,
        total_frames: page.total_frames,
    })
}

pub(super) fn probe_wav(name: &[u8], bytes: &[u8]) -> Result<AudioMeta, Diag> {
    let (fmt_off, fmt_len) = wav_chunk(bytes, b"fmt ").ok_or_else(|| {
        error::recoverable(
            code::DECODE_FAILED,
            format!("WAVE header parse failed ({}): missing fmt chunk", display(name)),
        )
    })?;
    if fmt_len < 16 {
        return Err(error::recoverable(
            code::DECODE_FAILED,
            format!("WAVE fmt chunk too short ({}): {fmt_len} bytes", display(name)),
        ));
    }
    let tag = u16::from_le_bytes([bytes[fmt_off], bytes[fmt_off + 1]]);
    let channels = u16::from_le_bytes([bytes[fmt_off + 2], bytes[fmt_off + 3]]);
    let sample_rate = u32::from_le_bytes([
        bytes[fmt_off + 4],
        bytes[fmt_off + 5],
        bytes[fmt_off + 6],
        bytes[fmt_off + 7],
    ]);
    let block_align = u16::from_le_bytes([bytes[fmt_off + 12], bytes[fmt_off + 13]]);
    let bits = u16::from_le_bytes([bytes[fmt_off + 14], bytes[fmt_off + 15]]);
    if channels == 0 || sample_rate == 0 {
        return Err(error::fatal(
            code::DECODE_FAILED,
            format!(
                "invalid WAVE header ({}): channels={channels} rate={sample_rate}",
                display(name)
            ),
        ));
    }
    if tag != 1 {
        return Ok(AudioMeta {
            codec: Codec::Acm,
            channels: 0,
            bits: 0,
            sample_rate: 0,
            total_frames: None,
        });
    }
    let total_frames = wav_chunk(bytes, b"data").and_then(|(_, len)| {
        let align = usize::from(block_align);
        (align > 0).then_some((len / align) as u64)
    });
    Ok(AudioMeta {
        codec: Codec::Wav,
        channels,
        bits,
        sample_rate,
        total_frames,
    })
}
