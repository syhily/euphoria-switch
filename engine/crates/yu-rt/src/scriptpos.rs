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

    fn decode_with(blob: &[u8], wire: ScriptPosWire) -> Result<Self, String> {
        let mut cur = Reader { data: blob, pos: 0 };
        if cur.take(MAGIC.len())? != MAGIC {
            return Err("SCRIPTPOS: magic mismatch (not an engine execution-position snapshot)".into());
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

fn push_u32(out: &mut Vec<u8>, v: u32) {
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
        let end = self.pos.checked_add(n).ok_or("SCRIPTPOS: length overflow")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_stack_layout_matches_engine() {
        let sp = ScriptPos::default();
        let blob = sp.encode().expect("encode");
        let mut expect = MAGIC.to_vec();
       
        expect.extend_from_slice(b"aaaaaa");
       
        expect.extend(std::iter::repeat_n(b'a', 24));
        assert_eq!(blob, expect);
        assert_eq!(ScriptPos::decode(&blob).unwrap(), sp);
    }

    #[test]
    fn nibble_order_and_frame_layout_match_engine() {
        let sp = ScriptPos {
            if_entries: vec![IfEntry {
                loop_depth: 0,
                entry_pc: 0x0a,
                end_pc: 0x0b,
            }],
            ..Default::default()
        };
        let blob = sp.encode().expect("encode");
        let mut expect = MAGIC.to_vec();
       
        expect.extend_from_slice(b"ab");
       
        expect.extend_from_slice(b"aaaaaaaaak");
        expect.extend_from_slice(b"aaaaaaal");

        expect.extend_from_slice(b"aaaa");

        expect.extend(std::iter::repeat_n(b'a', 24));

        assert_eq!(blob, expect);
        assert_eq!(ScriptPos::decode(&blob).unwrap(), sp);
    }

    #[test]
    fn roundtrip_preserves_all_fields() {
        let sp = ScriptPos {
            if_entries: vec![
                IfEntry {
                    loop_depth: 2,
                    entry_pc: 0x1234_5678,
                    end_pc: 0x9abc_def0,
                },
                IfEntry {
                    loop_depth: 0,
                    entry_pc: 0xffff_ffff,
                    end_pc: 0,
                },
            ],
            gosub_entries: vec![GosubEntry {
                if_depth: 1,
                loop_depth: 3,
                return_pc: 0x0bad_f00d,
                return_script: 0x1234,
            }],
            loop_entries: vec![LoopEntry {
                if_depth: 1,
                body_pc: 0x1111_1111,
                end_pc: 0x2222_2222,
                counter: 5,
                limit: -1,
            }],
            text_line: 0x7fff_ffff,
            pc: 0x8000_0000,
            script_name: b"data\\script\\eris\\stdlib\\ystdlib.yst".to_vec(),
            tail_byte: 0,
        };
        let blob = sp.encode().expect("encode");
        assert_eq!(
            blob.len(),
            8 + 2 + 2 * 18 + 2 + 20 + 2 + 34 + 8 + 8 + 8 + sp.script_name.len()
        );
        assert_eq!(ScriptPos::decode(&blob).unwrap(), sp);
    }

    #[test]
    fn gosub_return_script_is_wire_u32_and_decode_keeps_low16() {
        let sp = ScriptPos {
            gosub_entries: vec![GosubEntry {
                if_depth: 1,
                loop_depth: 2,
                return_pc: 0x0c,
                return_script: 0xabcd,
            }],
            ..Default::default()
        };
        let blob = sp.encode().expect("encode");
        assert_eq!(blob.len(), 8 + 2 + 2 + 2 + 20 + 8 + 8 + 8);
       
        let rec = &blob[12..];
        assert_eq!(&rec[0..2], b"ab");

        assert_eq!(&rec[2..4], b"ac");

        assert_eq!(&rec[4..12], b"aaaaaaam");

        assert_eq!(&rec[12..20], b"aaaaklmn");

       
        let mut tampered = blob.clone();
        tampered[12 + 12..12 + 16].copy_from_slice(b"abab");
        assert_eq!(
            ScriptPos::decode(&tampered).unwrap().gosub_entries[0].return_script,
            0xabcd
        );
    }

    #[test]
    fn decode_clamps_oversized_name_length_like_loader() {
        let sp = ScriptPos {
            script_name: vec![b'q'; MAX_SCRIPT_NAME],
            ..Default::default()
        };
        let mut blob = sp.encode().expect("encode");
       
        let over = (MAX_SCRIPT_NAME + 5) as u32;
        let mut name_len = Vec::new();
        push_u32(&mut name_len, over);
        blob[30..38].copy_from_slice(&name_len);
        let decoded = ScriptPos::decode(&blob).expect("decode");
        assert_eq!(decoded.script_name.len(), MAX_SCRIPT_NAME);
    }

    #[test]
    fn decode_hand_built_engine_blob() {
       
        let mut blob = MAGIC.to_vec();
        blob.extend_from_slice(b"ab");

        blob.extend_from_slice(b"aa");

        blob.extend_from_slice(b"aaaaaaak");

        blob.extend_from_slice(b"aaaaaaal");

        blob.extend_from_slice(b"ab");

        blob.extend_from_slice(b"ab");

        blob.extend_from_slice(b"ac");

        blob.extend_from_slice(b"aaaaaaam");

        blob.extend_from_slice(b"aaaaaaad");

        blob.extend_from_slice(b"ab");

        blob.extend_from_slice(b"ab");

        blob.extend_from_slice(b"aaaaaaan");

        blob.extend_from_slice(b"aaaaaaao");

        blob.extend_from_slice(b"aaaaaaac");

        blob.extend_from_slice(b"aaaaaaaf");

        blob.extend_from_slice(b"aaaaaaah");

        blob.extend_from_slice(b"aaaaaabb");

        blob.extend_from_slice(b"aaaaaaab");

        blob.push(b'x');
        let sp = ScriptPos::decode(&blob).expect("decode");
        assert_eq!(
            sp.if_entries,
            vec![IfEntry {
                loop_depth: 0,
                entry_pc: 0x0A,
                end_pc: 0x0B
            }]
        );
        assert_eq!(
            sp.gosub_entries,
            vec![GosubEntry {
                if_depth: 1,
                loop_depth: 2,
                return_pc: 0x0C,
                return_script: 3
            }]
        );
        assert_eq!(
            sp.loop_entries,
            vec![LoopEntry {
                if_depth: 1,
                body_pc: 0x0D,
                end_pc: 0x0E,
                counter: 2,
                limit: 5
            }]
        );
        assert_eq!(sp.text_line, 7);
        assert_eq!(sp.pc, 0x11);
        assert_eq!(sp.script_name, b"x");
    }

    #[test]
    fn decode_rejects_legacy_eight_byte_blob() {
        let legacy = [0u8, 1, 0, 0, 2, 0, 0, 0];
        let err = ScriptPos::decode(&legacy).unwrap_err();
        assert!(err.contains("legacy-kernel 8-byte"), "{err}");
    }

    #[test]
    fn decode_rejects_bad_magic_and_truncation() {
        let mut blob = ScriptPos::default().encode().unwrap();
        blob[0] = 0;
        assert!(ScriptPos::decode(&blob).is_err());
        let full = ScriptPos::default().encode().unwrap();
        assert!(ScriptPos::decode(&full[..full.len() - 1]).is_err());
    }

    #[test]
    fn decode_rejects_non_hex_chars_and_long_name() {
        let mut blob = ScriptPos::default().encode().unwrap();
        blob[8] = b'0';

        assert!(ScriptPos::decode(&blob).is_err());
        let sp = ScriptPos {
            script_name: vec![b'x'; MAX_SCRIPT_NAME + 1],
            ..Default::default()
        };
        assert!(sp.encode().is_err());
    }

   
   
   
   
   
   
    #[test]
    fn official_0479_task_blob_roundtrips_byte_exact() {
        const BLOB: [u8; 82] = [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
            0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x6d, 0x61, 0x61,
            0x61, 0x61, 0x61, 0x61, 0x65, 0x64, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x69,
            0x6b, 0x75, 0x72, 0x6f, 0x32, 0x5c, 0x73, 0x63, 0x72, 0x69, 0x70, 0x74, 0x5c, 0x75,
            0x73, 0x65, 0x72, 0x73, 0x63, 0x72, 0x69, 0x70, 0x74, 0x5c, 0x6e, 0x65, 0x77, 0x5c,
            0x30, 0x30, 0x5f, 0x6f, 0x70, 0x30, 0x30, 0x31, 0x2e, 0x74, 0x78, 0x74,
        ];
        let (sp, wire) =
            ScriptPos::decode_for_wire(&BLOB, WIRE_GOSUB_U16).expect("official 0.479 task block");
        assert_eq!(wire.map(|w| w.gosub_count), Some(GosubCount::U16));
        assert!(sp.if_entries.is_empty());
        assert!(sp.gosub_entries.is_empty());
        assert!(sp.loop_entries.is_empty());
        assert_eq!(sp.tail_byte, 0);
        assert_eq!(sp.text_line, 12);
        assert_eq!(sp.pc, 67);
        assert_eq!(sp.script_name, br"kuro2\script\userscript\new\00_op001.txt");
        assert_eq!(sp.encode_with_wire(WIRE_GOSUB_U16).unwrap(), BLOB);
    }

   
   
    #[test]
    fn official_0479_task_blob_with_gosub_frames_roundtrips() {
        const BLOB: [u8; 115] = [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63,
            0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x6c, 0x61, 0x61,
            0x61, 0x61, 0x61, 0x61, 0x69, 0x66, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
            0x62, 0x64, 0x70, 0x70, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x6c, 0x61, 0x61,
            0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
            0x61, 0x62, 0x65, 0x6b, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x62, 0x6b, 0x75,
            0x72, 0x6f, 0x32, 0x5c, 0x73, 0x63, 0x72, 0x69, 0x70, 0x74, 0x5c, 0x65, 0x72, 0x69,
            0x73, 0x5c, 0x65, 0x73, 0x5f, 0x73, 0x63, 0x65, 0x6e, 0x61, 0x72, 0x69, 0x6f, 0x2e,
            0x79, 0x73, 0x74,
        ];
        let (sp, _) = ScriptPos::decode_for_wire(&BLOB, WIRE_GOSUB_U16).expect("official 0.479 task block");
        assert_eq!(sp.gosub_entries.len(), 2);
        assert_eq!(sp.pc, 330);
        assert_eq!(sp.script_name, br"kuro2\script\eris\es_scenario.yst");
        assert_eq!(sp.encode_with_wire(WIRE_GOSUB_U16).unwrap(), BLOB);
    }

   
    #[test]
    fn wrong_wire_generation_is_rejected() {
        const BLOB: [u8; 115] = [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63,
            0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x6c, 0x61, 0x61,
            0x61, 0x61, 0x61, 0x61, 0x69, 0x66, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
            0x62, 0x64, 0x70, 0x70, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x6c, 0x61, 0x61,
            0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
            0x61, 0x62, 0x65, 0x6b, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x62, 0x6b, 0x75,
            0x72, 0x6f, 0x32, 0x5c, 0x73, 0x63, 0x72, 0x69, 0x70, 0x74, 0x5c, 0x65, 0x72, 0x69,
            0x73, 0x5c, 0x65, 0x73, 0x5f, 0x73, 0x63, 0x65, 0x6e, 0x61, 0x72, 0x69, 0x6f, 0x2e,
            0x79, 0x73, 0x74,
        ];
        assert!(ScriptPos::decode_with(&BLOB, WIRE_GOSUB_U8).is_err());
    }

   
   
   
   
   
    #[test]
    fn official_0495_task_blob_roundtrips_byte_exact() {
        const BLOB: [u8; 90] = [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x61, 0x61, 0x61, 0x62, 0x61, 0x61,
            0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x61, 0x61, 0x61, 0x61,
            0x61, 0x61, 0x69, 0x63, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
            0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x65, 0x6b, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
            0x63, 0x61, 0x64, 0x61, 0x74, 0x61, 0x5c, 0x73, 0x63, 0x72, 0x69, 0x70, 0x74, 0x5c,
            0x65, 0x72, 0x69, 0x73, 0x5c, 0x65, 0x73, 0x5f, 0x73, 0x63, 0x65, 0x6e, 0x61, 0x72,
            0x69, 0x6f, 0x2e, 0x79, 0x73, 0x74,
        ];
        let (sp, wire) =
            ScriptPos::decode_for_wire(&BLOB, WIRE_GOSUB_U8).expect("official 0.495 task block");
        assert_eq!(wire.map(|w| w.gosub_count), Some(GosubCount::U8));
        assert!(sp.if_entries.is_empty());
        assert_eq!(sp.gosub_entries.len(), 1);
        assert_eq!(sp.pc, 330);
        assert_eq!(sp.script_name, br"data\script\eris\es_scenario.yst");
        assert_eq!(sp.encode_with_wire(WIRE_GOSUB_U8).unwrap(), BLOB);
    }
}
