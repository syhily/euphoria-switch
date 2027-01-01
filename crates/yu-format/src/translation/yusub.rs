use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::text::TunnelTable;
use crate::translation::CallArg;
use crate::translation::LiteralSegment;
use crate::translation::ScenarioUnit;
use crate::translation::TranslationTable;

const MAGIC: &[u8; 4] = b"YSUB";
const VERSION: u32 = 1;
const HEADER_BYTES: usize = 44;

struct Writer {
    out: Vec<u8>,
}

impl Writer {
    fn u8(&mut self, value: u8) {
        self.out.push(value);
    }

    fn u16(&mut self, value: u16) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], pos: usize) -> Self {
        Self { bytes, pos }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], Diag> {
        let end = self.pos.checked_add(len).ok_or_else(|| bad("range overflow"))?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| bad("unexpected end of data"))?;
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, Diag> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, Diag> {
        Ok(u16::from_le_bytes([self.u8()?, self.u8()?]))
    }

    fn u32(&mut self) -> Result<u32, Diag> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn u64(&mut self) -> Result<u64, Diag> {
        let s = self.take(8)?;
        Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
    }

    fn count(&mut self) -> Result<usize, Diag> {
        usize::try_from(self.u32()?).map_err(|_| bad("count exceeds usize"))
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }
}

fn bad(detail: &str) -> Diag {
    Diag::fatal(code::MAGIC, Boundary::Format).with_detail(format!("yusub: {detail}"))
}

struct Pool {
    bytes: Vec<u8>,
}

impl Pool {
    fn push(&mut self, data: &[u8]) -> Result<(u32, u32), Diag> {
        let offset = u32::try_from(self.bytes.len()).map_err(|_| bad("string pool exceeds u32"))?;
        self.bytes.extend_from_slice(data);
        let len = u32::try_from(data.len()).map_err(|_| bad("entry exceeds u32"))?;
        Ok((offset, len))
    }
}

pub struct Yusub {
    pub table: TranslationTable,
    pub tunnel: Option<TunnelTable>,
}

impl Yusub {
    pub fn to_bytes(&self) -> Result<Vec<u8>, Diag> {
        let mut words: Vec<_> = self.table.words.iter().collect();
        words.sort_by_key(|(key, _)| **key);
        let mut calls: Vec<_> = self.table.calls.iter().collect();
        calls.sort_by_key(|(key, _)| **key);
        let mut literals: Vec<_> = self.table.literals.iter().collect();
        literals.sort_by_key(|(key, _)| **key);
        let mut scenarios: Vec<_> = self.table.scenarios.iter().collect();
        scenarios.sort_by(|(a, _), (b, _)| (&a.file, a.line).cmp(&(&b.file, b.line)));

        let tunnel_pairs: Vec<_> = self.tunnel.as_ref().into_iter().flat_map(|t| t.pairs()).collect();
        let mut pool = Pool { bytes: Vec::new() };
        let mut body = Writer { out: Vec::new() };

        for (pair, ch) in &tunnel_pairs {
            body.u8(pair[0]);
            body.u8(pair[1]);
            body.u32(u32::from(*ch));
        }
        for ((script_id, pc), bytes) in &words {
            body.u32(*script_id);
            body.u32(*pc);
            let (off, len) = pool.push(bytes)?;
            body.u32(off);
            body.u32(len);
        }
        for ((script_id, pc), entries) in &calls {
            body.u32(*script_id);
            body.u32(*pc);
            body.u32(u32::try_from(entries.len()).map_err(|_| bad("call entries exceed u32"))?);
            for entry in *entries {
                body.u32(entry.arg);
                let (off, len) = pool.push(&entry.bytes)?;
                body.u32(off);
                body.u32(len);
            }
        }
        for ((script_id, pc, window), entries) in &literals {
            body.u32(*script_id);
            body.u32(*pc);
            body.u16(*window);
            body.u32(u32::try_from(entries.len()).map_err(|_| bad("literal entries exceed u32"))?);
            for entry in *entries {
                body.u32(entry.segment);
                let (off, len) = pool.push(&entry.bytes)?;
                body.u32(off);
                body.u32(len);
            }
        }
        for (key, units) in &scenarios {
            let file_off = u32::try_from(pool.bytes.len()).map_err(|_| bad("string pool exceeds u32"))?;
            pool.bytes.extend_from_slice(key.file.as_bytes());
            body.u32(file_off);
            body.u32(u32::try_from(key.file.len()).map_err(|_| bad("file name exceeds u32"))?);
            body.u32(key.line);
            body.u32(u32::try_from(units.len()).map_err(|_| bad("scenario units exceed u32"))?);
            for unit in *units {
                body.u32(unit.seq);
                body.u8(match unit.kind {
                    UnitKind::Macro => 1,
                    UnitKind::Text => 0,
                });
                body.u16(0);
                let (name_off, name_len) = pool.push(&unit.name)?;
                body.u32(name_off);
                body.u32(name_len);
                let (off, len) = pool.push(&unit.bytes)?;
                body.u32(off);
                body.u32(len);
            }
        }

        body.u32(
            u32::try_from(self.table.speaker_name_prefixes.len())
                .map_err(|_| bad("speaker prefix count exceeds u32"))?,
        );
        for (match_prefix, display_prefix) in &self.table.speaker_name_prefixes {
            let (moff, mlen) = pool.push(match_prefix)?;
            let (doff, dlen) = pool.push(display_prefix)?;
            body.u32(moff);
            body.u32(mlen);
            body.u32(doff);
            body.u32(dlen);
        }

        let pool_offset = u32::try_from(HEADER_BYTES + body.out.len()).map_err(|_| bad("data exceeds u32"))?;
        let mut w = Writer { out: Vec::new() };
        w.out.extend_from_slice(MAGIC);
        w.u32(VERSION);
        w.u32(0);
        w.u64(self.tunnel.as_ref().map_or(0, TunnelTable::digest));
        w.u32(u32::try_from(tunnel_pairs.len()).map_err(|_| bad("tunnel pairs exceed u32"))?);
        w.u32(u32::try_from(words.len()).map_err(|_| bad("word count exceeds u32"))?);
        w.u32(u32::try_from(calls.len()).map_err(|_| bad("call group count exceeds u32"))?);
        w.u32(u32::try_from(literals.len()).map_err(|_| bad("literal group count exceeds u32"))?);
        w.u32(u32::try_from(scenarios.len()).map_err(|_| bad("scenario count exceeds u32"))?);
        w.u32(pool_offset);
        w.out.extend_from_slice(&body.out);
        w.out.extend_from_slice(&pool.bytes);
        Ok(w.out)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Diag> {
        let mut h = Reader::new(bytes, 0);
        if h.take(4)? != MAGIC {
            return Err(bad("invalid magic"));
        }
        let version = h.u32()?;
        if version != VERSION {
            return Err(bad("unsupported version"));
        }
        if h.u32()? != 0 {
            return Err(bad("unknown codec id"));
        }
        let tunnel_digest = h.u64()?;
        let tunnel_count = h.count()?;
        let word_count = h.count()?;
        let call_group_count = h.count()?;
        let literal_group_count = h.count()?;
        let scenario_count = h.count()?;
        let pool_offset = usize::try_from(h.u32()?).map_err(|_| bad("pool offset exceeds usize"))?;
        if pool_offset < HEADER_BYTES || pool_offset > bytes.len() {
            return Err(bad("pool offset out of bounds"));
        }
        let pool = &bytes[pool_offset..];
        let pool_slice = |offset: u32, len: u32| -> Result<Vec<u8>, Diag> {
            let start = usize::try_from(offset).map_err(|_| bad("pool offset exceeds usize"))?;
            let len = usize::try_from(len).map_err(|_| bad("pool length exceeds usize"))?;
            let end = start.checked_add(len).ok_or_else(|| bad("pool range overflow"))?;
            pool.get(start..end)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| bad("pool range out of bounds"))
        };

        let mut r = Reader::new(&bytes[HEADER_BYTES..pool_offset], 0);
        let mut tunnel_pairs = Vec::with_capacity(tunnel_count);
        for _ in 0..tunnel_count {
            let pair = [r.u8()?, r.u8()?];
            let codepoint = r.u32()?;
            let ch = char::from_u32(codepoint).ok_or_else(|| bad("invalid tunnel codepoint"))?;
            tunnel_pairs.push((pair, ch));
        }
        let tunnel = if tunnel_pairs.is_empty() && tunnel_digest == 0 {
            None
        } else {
            Some(TunnelTable::from_pairs(tunnel_pairs)?)
        };
        if tunnel_digest != 0 && tunnel.as_ref().map(TunnelTable::digest) != Some(tunnel_digest) {
            return Err(bad("tunnel digest mismatch"));
        }

        let mut table = TranslationTable {
            words: Default::default(),
            scenarios: Default::default(),
            scenario_files: Default::default(),
            calls: Default::default(),
            literals: Default::default(),
            literal_sites: Default::default(),
            speaker_name_prefixes: Default::default(),
        };

        for _ in 0..word_count {
            let script_id = r.u32()?;
            let pc = r.u32()?;
            let off = r.u32()?;
            let len = r.u32()?;
            table.insert_word(script_id, pc, pool_slice(off, len)?);
        }

        for _ in 0..call_group_count {
            let script_id = r.u32()?;
            let pc = r.u32()?;
            let n = r.count()?;
            let mut entries = Vec::with_capacity(n);
            for _ in 0..n {
                let arg = r.u32()?;
                let off = r.u32()?;
                let len = r.u32()?;
                entries.push(CallArg {
                    arg,
                    bytes: pool_slice(off, len)?,
                });
            }
            table.calls.insert((script_id, pc), entries);
        }

        for _ in 0..literal_group_count {
            let script_id = r.u32()?;
            let pc = r.u32()?;
            let window = r.u16()?;
            let n = r.count()?;
            let mut entries = Vec::with_capacity(n);
            for _ in 0..n {
                let segment = r.u32()?;
                let off = r.u32()?;
                let len = r.u32()?;
                entries.push(LiteralSegment {
                    segment,
                    bytes: pool_slice(off, len)?,
                });
            }
            table.literal_sites.insert((script_id, pc));
            table.literals.insert((script_id, pc, window), entries);
        }

        for _ in 0..scenario_count {
            let file_off = r.u32()?;
            let file_len = r.u32()?;
            let line = r.u32()?;
            let n = r.count()?;
            let file_bytes = pool_slice(file_off, file_len)?;
            let file = String::from_utf8(file_bytes).map_err(|_| bad("scenario filename is not UTF-8"))?;
            let mut units = Vec::with_capacity(n);
            for _ in 0..n {
                let seq = r.u32()?;
                let kind = match r.u8()? {
                    0 => UnitKind::Text,
                    1 => UnitKind::Macro,
                    _ => return Err(bad("unknown scenario unit kind")),
                };
                let _reserved = r.u16()?;
                let name_off = r.u32()?;
                let name_len = r.u32()?;
                let bytes_off = r.u32()?;
                let bytes_len = r.u32()?;
                units.push(ScenarioUnit {
                    seq,
                    kind,
                    name: pool_slice(name_off, name_len)?,
                    bytes: pool_slice(bytes_off, bytes_len)?,
                });
            }
            table.insert_scenario(&file, line, units);
        }

        if r.remaining() > 0 {
            let speaker_count = r.count()?;
            if speaker_count > r.remaining() / 16 {
                return Err(bad("speaker prefix count exceeds data"));
            }
            for _ in 0..speaker_count {
                let moff = r.u32()?;
                let mlen = r.u32()?;
                let doff = r.u32()?;
                let dlen = r.u32()?;
                table.insert_speaker_name_prefix(pool_slice(moff, mlen)?, pool_slice(doff, dlen)?);
            }
        }

        Ok(Self { table, tunnel })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnitKind {
    Macro,
    Text,
}
