pub const MAGIC: [u8; 8] = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];

pub const MAX_SCRIPT_NAME: usize = 0x106;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IfEntry {
    pub loop_depth: u8,

    pub entry_pc: u32,

    pub end_pc: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GosubEntry {
    pub if_depth: u8,

    pub loop_depth: u8,

    pub return_pc: u32,

    pub return_script: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoopEntry {
    pub if_depth: u8,

    pub body_pc: u32,

    pub end_pc: u32,

    pub counter: i64,

    pub limit: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptPos {
    pub if_entries: Vec<IfEntry>,
    pub gosub_entries: Vec<GosubEntry>,
    pub loop_entries: Vec<LoopEntry>,

    pub text_line: u32,

    pub pc: u32,

    pub script_name: Vec<u8>,

    pub tail_byte: u8,

    pub byte_24c: u8,
}

impl ScriptPos {
    pub fn decode(blob: &[u8]) -> Result<Self, String> {
        let mut cur = Reader { data: blob, pos: 0 };
        if cur.take(MAGIC.len())? != MAGIC {
            return Err("SCRIPTPOS: magic mismatch".into());
        }
        let if_n = cur.byte()? as usize;
        let mut if_entries = Vec::with_capacity(if_n);
        for _ in 0..if_n {
            if_entries.push(IfEntry {
                loop_depth: cur.byte()?,
                entry_pc: cur.u32()?,
                end_pc: cur.u32()?,
            });
        }
        let byte_24c = cur.byte()?;
        let gosub_n = cur.byte()? as usize;
        let mut gosub_entries = Vec::with_capacity(gosub_n);
        for _ in 0..gosub_n {
            gosub_entries.push(GosubEntry {
                if_depth: cur.byte()?,
                loop_depth: cur.byte()?,
                return_pc: cur.u32()?,
                return_script: {
                    cur.take(4)?;
                    u16::from_be_bytes([cur.byte()?, cur.byte()?])
                },
            });
        }
        let loop_n = cur.byte()? as usize;
        let mut loop_entries = Vec::with_capacity(loop_n);
        for _ in 0..loop_n {
            loop_entries.push(LoopEntry {
                if_depth: cur.byte()?,
                body_pc: cur.u32()?,
                end_pc: cur.u32()?,
                counter: i64::from(cur.u32()? as i32),
                limit: i64::from(cur.u32()? as i32),
            });
        }
        let tail_byte = cur.byte()?;
        let text_line = cur.u32()?;
        let pc = cur.u32()?;
        let mut name_len = cur.u32()? as usize;
        if name_len > MAX_SCRIPT_NAME {
            name_len = MAX_SCRIPT_NAME;
        }
        let script_name = cur.take(name_len)?.to_vec();
        if cur.pos != blob.len() {
            return Err(format!(
                "SCRIPTPOS: snapshot length mismatch: read {} / total {}",
                cur.pos,
                blob.len()
            ));
        }
        Ok(Self {
            if_entries,
            gosub_entries,
            loop_entries,
            text_line,
            pc,
            script_name,
            tail_byte,
            byte_24c,
        })
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if self.if_entries.len() > u8::MAX as usize
            || self.gosub_entries.len() > u8::MAX as usize
            || self.loop_entries.len() > u8::MAX as usize
        {
            return Err("SCRIPTPOS: stack depth exceeds the engine byte cap (255)".into());
        }
        if self.script_name.len() > MAX_SCRIPT_NAME {
            return Err(format!(
                "SCRIPTPOS: script name {} exceeds the engine cap {MAX_SCRIPT_NAME} bytes",
                self.script_name.len()
            ));
        }
        let mut out = Vec::with_capacity(
            8 + 2
                + self.if_entries.len() * 18
                + 4
                + self.gosub_entries.len() * 20
                + 2
                + self.loop_entries.len() * 34
                + 26
                + self.script_name.len(),
        );
        out.extend_from_slice(&MAGIC);
        push_byte(&mut out, self.if_entries.len() as u8);
        for e in &self.if_entries {
            push_byte(&mut out, e.loop_depth);
            push_u32(&mut out, e.entry_pc);
            push_u32(&mut out, e.end_pc);
        }
        push_byte(&mut out, self.byte_24c);
        push_byte(&mut out, self.gosub_entries.len() as u8);
        for e in &self.gosub_entries {
            push_byte(&mut out, e.if_depth);
            push_byte(&mut out, e.loop_depth);
            push_u32(&mut out, e.return_pc);
            push_u32(&mut out, e.return_script as u32);
        }
        push_byte(&mut out, self.loop_entries.len() as u8);
        for e in &self.loop_entries {
            push_byte(&mut out, e.if_depth);
            push_u32(&mut out, e.body_pc);
            push_u32(&mut out, e.end_pc);
            push_u32(&mut out, e.counter as u32);
            push_u32(&mut out, e.limit as u32);
        }
        push_byte(&mut out, self.tail_byte);
        push_u32(&mut out, self.text_line);
        push_u32(&mut out, self.pc);
        push_u32(&mut out, self.script_name.len() as u32);
        out.extend_from_slice(&self.script_name);
        Ok(out)
    }
}

pub(super) fn push_byte(out: &mut Vec<u8>, v: u8) {
    out.push(b'a' + (v >> 4));
    out.push(b'a' + (v & 0x0f));
}

pub fn push_u32(out: &mut Vec<u8>, v: u32) {
    push_byte(out, (v >> 24) as u8);
    push_byte(out, (v >> 16) as u8);
    push_byte(out, (v >> 8) as u8);
    push_byte(out, v as u8);
}

pub(super) struct Reader<'a> {
    pub(super) data: &'a [u8],
    pub(super) pos: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).ok_or("SCRIPTPOS: length overflow")?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or_else(|| format!("SCRIPTPOS: truncated (needs {n} bytes)"))?;
        self.pos = end;
        Ok(slice)
    }

    pub(super) fn byte(&mut self) -> Result<u8, String> {
        let hi = self.take(1)?[0];
        let lo = self.take(1)?[0];
        if !(b'a'..=b'p').contains(&hi) || !(b'a'..=b'p').contains(&lo) {
            return Err(format!(
                "SCRIPTPOS: invalid hex character {:?}/{:?} (expected 'a'..='p')",
                hi as char, lo as char
            ));
        }
        Ok(((hi - b'a') << 4) | (lo - b'a'))
    }

    pub(super) fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes([
            self.byte()?,
            self.byte()?,
            self.byte()?,
            self.byte()?,
        ]))
    }
}
