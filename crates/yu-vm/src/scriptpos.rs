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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptPosWire {
    pub gosub_count: GosubCount,

    pub tail_byte: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GosubCount {
    U8,

    U16,
}

pub const WIRE_GOSUB_U16: ScriptPosWire = ScriptPosWire {
    gosub_count: GosubCount::U16,
    tail_byte: true,
};

pub const WIRE_GOSUB_U8: ScriptPosWire = ScriptPosWire {
    gosub_count: GosubCount::U8,
    tail_byte: false,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptPos {
    pub if_entries: Vec<IfEntry>,
    pub gosub_entries: Vec<GosubEntry>,
    pub loop_entries: Vec<LoopEntry>,

    pub text_line: u32,

    pub pc: u32,

    pub script_name: Vec<u8>,

    pub tail_byte: u8,
}

impl ScriptPos {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        self.encode_with(WIRE_GOSUB_U8)
    }

    #[must_use]
    pub fn encode_with_wire(&self, wire: ScriptPosWire) -> Result<Vec<u8>, String> {
        self.encode_with(wire)
    }

    fn encode_with(&self, wire: ScriptPosWire) -> Result<Vec<u8>, String> {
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
                + 2
                + self.gosub_entries.len() * 20
                + 2
                + self.loop_entries.len() * 34
                + 8
                + 8
                + 8
                + self.script_name.len(),
        );
        out.extend_from_slice(&MAGIC);
        push_byte(&mut out, self.if_entries.len() as u8);
        for e in &self.if_entries {
            push_byte(&mut out, e.loop_depth);
            push_u32(&mut out, e.entry_pc);
            push_u32(&mut out, e.end_pc);
        }
        match wire.gosub_count {
            GosubCount::U16 => {
                let n = self.gosub_entries.len() as u16;
                push_byte(&mut out, (n >> 8) as u8);
                push_byte(&mut out, n as u8);
            }
            GosubCount::U8 => push_byte(&mut out, self.gosub_entries.len() as u8),
        }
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

        if wire.tail_byte {
            push_byte(&mut out, self.tail_byte);
        }
        push_u32(&mut out, self.text_line);
        push_u32(&mut out, self.pc);
        push_u32(&mut out, self.script_name.len() as u32);
        out.extend_from_slice(&self.script_name);
        Ok(out)
    }

    pub fn decode(blob: &[u8]) -> Result<Self, String> {
        if blob.len() == 8 && blob != MAGIC {
            return Err(
                "SCRIPTPOS: legacy-kernel 8-byte blob is incompatible; use the 0.495 engine string or regenerate the save".into(),
            );
        }
        Self::decode_for_wire(blob, WIRE_GOSUB_U8).map(|(sp, _)| sp)
    }

    pub fn decode_for_wire(
        blob: &[u8],
        preferred: ScriptPosWire,
    ) -> Result<(Self, Option<ScriptPosWire>), String> {
        if blob.len() == 8 && blob != MAGIC {
            return Err(
                "SCRIPTPOS: legacy-kernel 8-byte blob is incompatible; use the 0.495 engine string or regenerate the save".into(),
            );
        }

        let order: [ScriptPosWire; 2] = if preferred == WIRE_GOSUB_U16 {
            [WIRE_GOSUB_U16, WIRE_GOSUB_U8]
        } else {
            [WIRE_GOSUB_U8, WIRE_GOSUB_U16]
        };
        let mut first_err: Option<String> = None;
        for wire in order {
            match Self::decode_with(blob, wire) {
                Ok(sp) => return Ok((sp, Some(wire))),
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
        }

        if let Ok(sp) = Self::decode_legacy(blob) {
            return Ok((sp, None));
        }
        Err(first_err.unwrap_or_else(|| "SCRIPTPOS: unrecognized wire format".into()))
    }

    pub fn decode_with(blob: &[u8], wire: ScriptPosWire) -> Result<Self, String> {
        let mut cur = Reader { data: blob, pos: 0 };
        if cur.take(MAGIC.len())? != MAGIC {
            return Err(
                "SCRIPTPOS: magic mismatch (not an engine execution-position snapshot)".into(),
            );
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

        let gosub_n = match wire.gosub_count {
            GosubCount::U16 => {
                let _hi = cur.byte()?;
                cur.byte()? as usize
            }
            GosubCount::U8 => cur.byte()? as usize,
        };
        let mut gosub_entries = Vec::with_capacity(gosub_n);
        for _ in 0..gosub_n {
            gosub_entries.push(GosubEntry {
                if_depth: cur.byte()?,
                loop_depth: cur.byte()?,
                return_pc: cur.u32()?,

                return_script: cur.u32()? as u16,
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
        let tail_byte = if wire.tail_byte { cur.byte()? } else { 0 };
        let text_line = cur.u32()?;
        let pc = cur.u32()?;
        let mut name_len = cur.u32()? as usize;
        if name_len > MAX_SCRIPT_NAME {
            name_len = MAX_SCRIPT_NAME;
        }
        let script_name = cur.take(name_len)?.to_vec();
        if cur.pos != blob.len() {
            return Err(format!(
                "SCRIPTPOS: the wire format ({wire:?}) was not exactly consumed: read {} / total {}",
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
        })
    }

    fn decode_legacy(blob: &[u8]) -> Result<Self, String> {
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
        let gosub_n = cur.byte()? as usize;
        let mut gosub_entries = Vec::with_capacity(gosub_n);
        for _ in 0..gosub_n {
            gosub_entries.push(GosubEntry {
                if_depth: cur.byte()?,
                loop_depth: cur.byte()?,
                return_pc: cur.u32()?,
                return_script: cur.u32()? as u16,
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
        let text_line = cur.u32()?;
        let pc = cur.u32()?;
        let mut name_len = cur.u32()? as usize;
        if name_len > MAX_SCRIPT_NAME {
            name_len = MAX_SCRIPT_NAME;
        }
        let script_name = cur.take(name_len)?.to_vec();
        if cur.pos != blob.len() {
            return Err(format!(
                "SCRIPTPOS: the legacy layout was not exactly consumed: read {} / total {}",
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
            tail_byte: 0,
        })
    }
}

fn push_byte(out: &mut Vec<u8>, v: u8) {
    out.push(b'a' + (v >> 4));
    out.push(b'a' + (v & 0x0f));
}

pub fn push_u32(out: &mut Vec<u8>, v: u32) {
    push_byte(out, (v >> 24) as u8);
    push_byte(out, (v >> 16) as u8);
    push_byte(out, (v >> 8) as u8);
    push_byte(out, v as u8);
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or("SCRIPTPOS: length overflow")?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or_else(|| format!("SCRIPTPOS: truncated (needs {n} bytes)"))?;
        self.pos = end;
        Ok(slice)
    }

    fn byte(&mut self) -> Result<u8, String> {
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

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes([
            self.byte()?,
            self.byte()?,
            self.byte()?,
            self.byte()?,
        ]))
    }
}
