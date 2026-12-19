use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::truncated;
use crate::container::u32_at;

pub const MAGIC: [u8; 4] = *b"YSMV";

pub const HEADER_BYTES: usize = 0x20;

pub const XOR_BASE: u8 = 0x10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct YmvInfo {
    pub version: u32,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub has_alpha: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YmvFrame<'a> {
    pub color: &'a [u8],

    pub alpha: Option<&'a [u8]>,
}

#[must_use]
pub fn decrypt_plane(plane: &[u8]) -> Vec<u8> {
    let mut out = plane.to_vec();
    decrypt_in_place(&mut out);
    out
}

pub fn decrypt_in_place(plane: &mut [u8]) {
    for (i, byte) in plane.iter_mut().enumerate() {
        *byte ^= (i as u8 & 0x0f) + XOR_BASE;
    }
}

#[derive(Clone, Debug)]
pub struct DecryptedYmv {
    buf: Vec<u8>,
    info: YmvInfo,
    spans: Vec<(usize, usize, usize)>,
}

#[derive(Clone, Debug)]
pub struct YmvIndex {
    info: YmvInfo,
    spans: Vec<(u64, usize, usize)>,
}

impl YmvIndex {
    pub fn tables_len(info: YmvInfo, origin: &[u8]) -> Result<usize, Diag> {
        let table_bytes = (info.frames as usize)
            .checked_mul(12)
            .ok_or_else(|| limit_diag(origin, 8, "frame count × 12 overflows 32 bits"))?;
        HEADER_BYTES
            .checked_add(table_bytes)
            .ok_or_else(|| limit_diag(origin, 8, "table region end overflow"))
    }

    pub fn parse_tables(buf: &[u8], file_len: u64, origin: &[u8]) -> Result<Self, Diag> {
        let info = Ymv::parse_header(buf, origin)?;
        let tables_end = Self::tables_len(info, origin)?;
        if buf.len() < tables_end {
            return Err(truncated(origin, tables_end, buf.len(), "YSMV three tables"));
        }
        let frames = info.frames as usize;
        let color_lens = HEADER_BYTES + frames * 4;
        let alpha_lens = HEADER_BYTES + frames * 8;
        let tables_end_u64 = tables_end as u64;
        let mut spans = Vec::with_capacity(frames);
        for i in 0..frames {
            let start = u64::from(u32_at(buf, HEADER_BYTES + i * 4));
            let color_len = u32_at(buf, color_lens + i * 4) as usize;
            let alpha_len = if info.has_alpha {
                u32_at(buf, alpha_lens + i * 4) as usize
            } else {
                0
            };
            let end = start
                .checked_add(color_len as u64)
                .and_then(|value| value.checked_add(alpha_len as u64))
                .ok_or_else(|| limit_diag(origin, tables_end_u64, format!("segment range of frame {i} overflows")))?;
            if end > file_len || start < tables_end_u64 {
                return Err(Diag::fatal(code::LIMIT, Boundary::Format)
                    .at_data(origin, tables_end_u64)
                    .with_detail(format!(
                        "segment range of frame {i} is out of bounds (offset/length tables inconsistent with file length {file_len})"
                    )));
            }
            spans.push((start, color_len, alpha_len));
        }
        Ok(Self { info, spans })
    }

    #[must_use]
    pub fn info(&self) -> YmvInfo {
        self.info
    }

    #[must_use]
    pub fn frame_span(&self, index: u32) -> Option<(u64, usize, usize)> {
        self.spans.get(index as usize).copied()
    }
}

impl DecryptedYmv {
    pub fn parse(bytes: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        Self::from_vec(bytes.to_vec(), origin)
    }

    pub fn from_vec(mut buf: Vec<u8>, origin: &[u8]) -> Result<Self, Diag> {
        let (info, spans) = {
            let borrowed = Ymv::parse(&buf, origin)?;
            let mut spans = Vec::with_capacity(borrowed.frames() as usize);
            for i in 0..borrowed.frames() {
                spans.push(
                    borrowed
                        .frame_spans(i)
                        .ok_or_else(|| limit_diag(origin, 0, format!("segment range of frame {i} is unreadable")))?,
                );
            }
            (borrowed.info(), spans)
        };
        for &(start, color_len, alpha_len) in &spans {
            let color_end = start + color_len;
            decrypt_in_place(&mut buf[start..color_end]);
            if alpha_len > 0 {
                decrypt_in_place(&mut buf[color_end..color_end + alpha_len]);
            }
        }
        Ok(Self { buf, info, spans })
    }

    #[must_use]
    pub fn info(&self) -> YmvInfo {
        self.info
    }

    #[must_use]
    pub fn frame_planes(&self, index: u32) -> Option<(&[u8], Option<&[u8]>)> {
        let (start, color_len, alpha_len) = *self.spans.get(index as usize)?;
        let color = self.buf.get(start..start + color_len)?;
        let alpha = if alpha_len > 0 {
            Some(self.buf.get(start + color_len..start + color_len + alpha_len)?)
        } else {
            None
        };
        Some((color, alpha))
    }

    #[must_use]
    pub fn resident_bytes(&self) -> usize {
        self.buf.len()
    }
}

fn limit_diag(origin: &[u8], at: u64, detail: impl Into<String>) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(detail.into())
}

#[derive(Clone, Debug)]
pub struct Ymv<'a> {
    pub(super) buf: &'a [u8],
    pub(super) info: YmvInfo,
    pub(super) tables: usize,
    pub(super) color_lens: usize,
    pub(super) alpha_lens: usize,
}

impl<'a> Ymv<'a> {
    pub fn parse_header(buf: &[u8], origin: &[u8]) -> Result<YmvInfo, Diag> {
        if buf.len() < HEADER_BYTES {
            return Err(truncated(origin, HEADER_BYTES, buf.len(), "YSMV header"));
        }
        if buf[0..4] != MAGIC {
            return Err(Diag::fatal(code::MAGIC, Boundary::Format)
                .at_data(origin, 0)
                .with_detail(format!(
                    "bad magic: expected \"YSMV\", got {:?}",
                    String::from_utf8_lossy(&buf[0..4])
                )));
        }
        let frames = u32_at(buf, 8);
        if frames == 0 {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, 8)
                .with_detail(
                    "frame count is 0 (the official parser still builds an empty structure; no output)".to_string(),
                ));
        }
        Ok(YmvInfo {
            version: u32_at(buf, 4),
            frames,
            width: u32_at(buf, 0x10),
            height: u32_at(buf, 0x14),
            fps: u32_at(buf, 0x18),
            has_alpha: u32_at(buf, 0x0c) == 1,
        })
    }

    pub fn parse(buf: &'a [u8], origin: &[u8]) -> Result<Self, Diag> {
        let info = Self::parse_header(buf, origin)?;
        let frames = info.frames;
        let frames_usize = frames as usize;
        let table_bytes = frames_usize
            .checked_mul(12)
            .ok_or_else(|| limit_diag(origin, 8, "frame count × 12 overflows 32 bits"))?;
        let tables_end = HEADER_BYTES
            .checked_add(table_bytes)
            .ok_or_else(|| limit_diag(origin, 8, "table region end overflow"))?;
        if buf.len() < tables_end {
            return Err(truncated(origin, tables_end, buf.len(), "YSMV three tables"));
        }
        let ymv = Self {
            buf,
            info,
            tables: HEADER_BYTES,
            color_lens: HEADER_BYTES + frames_usize * 4,
            alpha_lens: HEADER_BYTES + frames_usize * 8,
        };
        for i in 0..frames {
            ymv.span(i).ok_or_else(|| {
                Diag::fatal(code::LIMIT, Boundary::Format)
                    .at_data(origin, tables_end as u64)
                    .with_detail(format!(
                        "segment range of frame {i} is out of bounds (offset/length tables inconsistent with file length {})",
                        buf.len()
                    ))
            })?;
        }
        Ok(ymv)
    }

    #[must_use]
    pub fn info(&self) -> YmvInfo {
        self.info
    }

    #[must_use]
    pub fn frames(&self) -> u32 {
        self.info.frames
    }

    #[must_use]
    pub fn frame_planes(&self, index: u32) -> Option<YmvFrame<'a>> {
        let (start, color_len, alpha_len) = self.span(index)?;
        let color_end = start.checked_add(color_len as usize)?;
        let color = self.buf.get(start..color_end)?;
        let alpha = if self.info.has_alpha && alpha_len > 0 {
            let alpha_end = color_end.checked_add(alpha_len as usize)?;
            Some(self.buf.get(color_end..alpha_end)?)
        } else {
            None
        };
        Some(YmvFrame { color, alpha })
    }

    #[must_use]
    pub fn frame_jpegs(&self, index: u32) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
        let planes = self.frame_planes(index)?;
        let color = decrypt_plane(planes.color);
        let alpha = planes.alpha.map(decrypt_plane);
        Some((color, alpha))
    }

    #[must_use]
    pub fn frame_spans(&self, index: u32) -> Option<(usize, usize, usize)> {
        self.span(index)
            .map(|(start, color, alpha)| (start, color as usize, alpha as usize))
    }

    pub(super) fn span(&self, index: u32) -> Option<(usize, u32, u32)> {
        let i = index as usize;
        if index >= self.info.frames {
            return None;
        }
        let start = u32_at(self.buf, self.tables + i * 4) as usize;
        let color_len = u32_at(self.buf, self.color_lens + i * 4);
        let alpha_len = if self.info.has_alpha {
            u32_at(self.buf, self.alpha_lens + i * 4)
        } else {
            0
        };
        let end = start.checked_add(color_len as usize)?.checked_add(alpha_len as usize)?;
        if end > self.buf.len() || start < self.alpha_lens + self.info.frames as usize * 4 {
            return None;
        }
        Some((start, color_len, alpha_len))
    }
}
