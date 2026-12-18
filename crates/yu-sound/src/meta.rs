mod probe;
pub use probe::probe;

use yu_diag::Diag;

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

#[must_use]
pub fn ogg_is_opus(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || &bytes[0..4] != b"OggS" {
        return false;
    }
    let end = bytes.len().min(1024);
    bytes[..end].windows(8).any(|w| w == b"OpusHead")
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
