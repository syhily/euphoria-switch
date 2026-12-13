use yu_log::Diag;

use crate::decode::Codec;
use crate::error::{self, code};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioMeta {
    pub codec: Codec,
    pub channels: u16,
    pub bits: u16,
    pub sample_rate: u32,

    pub total_frames: Option<u64>,
}

impl AudioMeta {
    pub fn total_ms(&self) -> Option<i64> {
        let frames = self.total_frames?;
        if self.sample_rate == 0 {
            return Some(0);
        }
        let ms = (u128::from(frames) * 1000 + u128::from(self.sample_rate) / 2)
            / u128::from(self.sample_rate);
        Some(ms as i64)
    }

    pub fn is_exact(&self) -> bool {
        self.total_frames.is_some() && self.sample_rate != 0
    }
}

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

#[must_use]
pub(crate) fn ogg_is_opus(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || &bytes[0..4] != b"OggS" {
        return false;
    }
    let end = bytes.len().min(1024);
    bytes[..end].windows(8).any(|w| w == b"OpusHead")
}

fn probe_opus(name: &[u8], bytes: &[u8]) -> Result<AudioMeta, Diag> {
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
        total_frames: page
            .total_frames
            .map(|granule| granule.saturating_sub(pre_skip)),
    })
}

fn probe_ogg(name: &[u8], bytes: &[u8]) -> Result<AudioMeta, Diag> {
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
        return Err(fail(
            "first packet is not the Vorbis ident header".to_string(),
        ));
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

struct OggScan<'a> {
    first_payload: Option<&'a [u8]>,
    total_frames: Option<u64>,
}

fn ogg_scan(bytes: &[u8]) -> Option<OggScan<'_>> {
    let first = first_page(bytes)?;
    let first_payload = Some(first.payload);

    if let Some(total) = last_granule(bytes, first.serial, 8 * 1024)
        .or_else(|| last_granule(bytes, first.serial, 160 * 1024))
    {
        return Some(OggScan {
            first_payload,
            total_frames: Some(total),
        });
    }

    scan_forward(bytes, first_payload)
}

struct FirstPage<'a> {
    serial: u32,
    payload: &'a [u8],
}

fn first_page(bytes: &[u8]) -> Option<FirstPage<'_>> {
    let search_end = bytes.len().min(64 * 1024);
    let mut off = 0usize;
    while off + 27 <= search_end {
        if &bytes[off..off + 4] == b"OggS" {
            if let Some(page) = parse_page(bytes, off) {
                return Some(FirstPage {
                    serial: page.serial,
                    payload: &bytes[page.payload_start..page.payload_end],
                });
            }
        }
        off += 1;
    }
    None
}

struct Page {
    serial: u32,
    granule: i64,
    payload_start: usize,
    payload_end: usize,
}

fn parse_page(bytes: &[u8], off: usize) -> Option<Page> {
    if off + 27 > bytes.len() || &bytes[off..off + 4] != b"OggS" {
        return None;
    }
    let granule = i64::from_le_bytes([
        bytes[off + 6],
        bytes[off + 7],
        bytes[off + 8],
        bytes[off + 9],
        bytes[off + 10],
        bytes[off + 11],
        bytes[off + 12],
        bytes[off + 13],
    ]);
    let serial = u32::from_le_bytes([
        bytes[off + 14],
        bytes[off + 15],
        bytes[off + 16],
        bytes[off + 17],
    ]);
    let segments = usize::from(bytes[off + 26]);
    if segments == 0 || off + 27 + segments > bytes.len() {
        return None;
    }
    let mut body = 0usize;
    for &lace in &bytes[off + 27..off + 27 + segments] {
        body += usize::from(lace);
    }
    let payload_start = off + 27 + segments;
    let payload_end = payload_start.checked_add(body)?;
    if payload_end > bytes.len() {
        return None;
    }
    Some(Page {
        serial,
        granule,
        payload_start,
        payload_end,
    })
}

fn last_granule(bytes: &[u8], serial: u32, window: usize) -> Option<u64> {
    if bytes.len() < 27 {
        return None;
    }
    let start = bytes.len().saturating_sub(window);
    let mut i = bytes.len() - 4;
    loop {
        if i < start {
            return None;
        }
        if &bytes[i..i + 4] == b"OggS" {
            if let Some(page) = parse_page(bytes, i) {
                let trailing = &bytes[page.payload_end..];
                if page.serial == serial && page.granule >= 0 && trailing.iter().all(|&b| b == 0) {
                    return Some(page.granule as u64);
                }
            }
        }
        if i == 0 {
            return None;
        }
        i -= 1;
    }
}

fn scan_forward<'a>(bytes: &'a [u8], first_payload: Option<&'a [u8]>) -> Option<OggScan<'a>> {
    let mut off = 0usize;
    let search_end = bytes.len().min(64 * 1024);
    while off + 4 <= search_end && &bytes[off..off + 4] != b"OggS" {
        off += 1;
    }
    let mut serial: Option<u32> = None;
    let mut last_granule: Option<u64> = None;
    let mut other_audio_stream = false;
    while off + 27 <= bytes.len() {
        let page = parse_page(bytes, off)?;
        match serial {
            None => serial = Some(page.serial),
            Some(first) => {
                if first != page.serial && page.granule > 0 {
                    other_audio_stream = true;
                }
            }
        }
        if Some(page.serial) == serial && page.granule >= 0 {
            last_granule = Some(page.granule as u64);
        }
        off = page.payload_end;
    }
    Some(OggScan {
        first_payload,
        total_frames: if other_audio_stream {
            None
        } else {
            last_granule
        },
    })
}

fn probe_wav(name: &[u8], bytes: &[u8]) -> Result<AudioMeta, Diag> {
    let (fmt_off, fmt_len) = wav_chunk(bytes, b"fmt ").ok_or_else(|| {
        error::recoverable(
            code::DECODE_FAILED,
            format!(
                "WAVE header parse failed ({}): missing fmt chunk",
                display(name)
            ),
        )
    })?;
    if fmt_len < 16 {
        return Err(error::recoverable(
            code::DECODE_FAILED,
            format!(
                "WAVE fmt chunk too short ({}): {fmt_len} bytes",
                display(name)
            ),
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

fn wav_chunk(bytes: &[u8], want: &[u8; 4]) -> Option<(usize, usize)> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut off = 12usize;
    while off + 8 <= bytes.len() {
        let id = &bytes[off..off + 4];
        let size = u32::from_le_bytes([
            bytes[off + 4],
            bytes[off + 5],
            bytes[off + 6],
            bytes[off + 7],
        ]) as usize;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(frames: u32, rate: u32, channels: u16) -> Vec<u8> {
        let block = channels * 2;
        let data = frames * u32::from(block);
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data.to_le_bytes());
        out.resize(out.len() + data as usize, 0);
        out
    }

    #[test]
    fn wav_total_frames_from_data_len() {
        let meta = probe(b"a", &wav(44100, 44100, 2)).expect("probe");
        assert_eq!(meta.codec, Codec::Wav);
        assert_eq!(meta.channels, 2);
        assert_eq!(meta.sample_rate, 44100);
        assert_eq!(meta.total_frames, Some(44100));
        assert_eq!(meta.total_ms(), Some(1000));
        assert!(meta.is_exact());
    }

    #[test]
    fn wav_total_matches_pcm_conversion_exactly() {
        for (frames, rate) in [
            (1u32, 44100u32),
            (1000, 44100),
            (132300, 44100),
            (48001, 48000),
        ] {
            let bytes = wav(frames, rate, 1);
            let meta = probe(b"a", &bytes).expect("probe");
            let pcm = crate::decode::decode(b"a", &bytes).expect("decode");
            assert_eq!(
                meta.total_ms(),
                Some(pcm.total_ms()),
                "frames={frames} rate={rate}"
            );
        }
    }

    #[test]
    fn non_pcm_wav_reports_unknown_duration() {
        let mut bytes = wav(10, 44100, 1);

        bytes[20] = 3;
        let meta = probe(b"a", &bytes).expect("probe");
        assert_eq!(meta.codec, Codec::Acm);
        assert!(!meta.is_exact());
        assert_eq!(meta.total_ms(), None);
    }

    #[test]
    fn ogg_ident_and_granule_are_read_without_decoding() {
        fn page(serial: u32, granule: i64, payload: &[u8]) -> Vec<u8> {
            assert!(payload.len() <= 255);
            let mut out = Vec::new();
            out.extend_from_slice(b"OggS");
            out.push(0);

            out.push(if granule < 0 { 0x00 } else { 0x04 });

            out.extend_from_slice(&granule.to_le_bytes());
            out.extend_from_slice(&serial.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());

            out.extend_from_slice(&0u32.to_le_bytes());

            out.push(1);

            out.push(payload.len() as u8);
            out.extend_from_slice(payload);
            out
        }
        let mut ident = vec![0x01];
        ident.extend_from_slice(b"vorbis");
        ident.extend_from_slice(&0u32.to_le_bytes());
        ident.push(2);
        ident.extend_from_slice(&44100u32.to_le_bytes());
        ident.extend_from_slice(&0u32.to_le_bytes());
        ident.extend_from_slice(&0u32.to_le_bytes());
        ident.extend_from_slice(&0u32.to_le_bytes());
        ident.push(0xb8);
        let mut bytes = page(7, 0, &ident);
        bytes.extend_from_slice(&page(7, 12345, &[0u8; 4]));
        assert!(
            !ogg_is_opus(&bytes),
            "Vorbis must not be misdetected as Opus"
        );
        let meta = probe(b"a.ogg", &bytes).expect("probe");
        assert_eq!(meta.codec, Codec::Ogg);
        assert_eq!(meta.channels, 2);
        assert_eq!(meta.sample_rate, 44100);
        assert_eq!(meta.total_frames, Some(12345));
        let expected = ((12345u128 * 1000 + 44100 / 2) / 44100) as i64;
        assert_eq!(meta.total_ms(), Some(expected));
    }

    #[test]
    fn ogg_opus_head_and_granule_are_read() {
        fn page(serial: u32, granule: i64, payload: &[u8]) -> Vec<u8> {
            assert!(payload.len() <= 255);
            let mut out = Vec::new();
            out.extend_from_slice(b"OggS");
            out.push(0);
            out.push(if granule < 0 { 0x00 } else { 0x04 });
            out.extend_from_slice(&granule.to_le_bytes());
            out.extend_from_slice(&serial.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.push(1);
            out.push(payload.len() as u8);
            out.extend_from_slice(payload);
            out
        }
        let mut head = b"OpusHead".to_vec();
        head.push(1);

        head.push(2);

        head.extend_from_slice(&312u16.to_le_bytes());

        head.extend_from_slice(&48_000u32.to_le_bytes());

        head.extend_from_slice(&0i16.to_le_bytes());

        head.push(0);

        let mut bytes = page(9, 0, &head);

        bytes.extend_from_slice(&page(9, 12_345 + 312, &[0u8; 4]));
        assert!(ogg_is_opus(&bytes), "OpusHead must be detected as Opus");
        let meta = probe(b"a.opus", &bytes).expect("probe");
        assert_eq!(meta.codec, Codec::Ogg);
        assert_eq!(meta.channels, 2);
        assert_eq!(meta.bits, 16);
        assert_eq!(meta.sample_rate, 48_000, "Opus always decodes at 48 kHz");
        assert_eq!(meta.total_frames, Some(12_345));
        assert_eq!(meta.total_ms(), Some(257));
        assert!(meta.is_exact());
    }

    #[test]
    fn unknown_container_fails_like_decode() {
        let err = probe(b"a", b"nope").expect_err("must fail");
        assert_eq!(err.code, code::DECODE_FAILED);
    }
}
