use super::*;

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
            return Err(truncated(
                origin,
                tables_end,
                buf.len(),
                "YSMV three tables",
            ));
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
        let end = start
            .checked_add(color_len as usize)?
            .checked_add(alpha_len as usize)?;
        if end > self.buf.len() || start < self.alpha_lens + self.info.frames as usize * 4 {
            return None;
        }
        Some((start, color_len, alpha_len))
    }
}
