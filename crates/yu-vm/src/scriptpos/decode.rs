use super::reader::Reader;
use crate::scriptpos::GosubCount;
use crate::scriptpos::GosubEntry;
use crate::scriptpos::IfEntry;
use crate::scriptpos::LoopEntry;
use crate::scriptpos::MAGIC;
use crate::scriptpos::MAX_SCRIPT_NAME;
use crate::scriptpos::ScriptPos;
use crate::scriptpos::ScriptPosWire;
use crate::scriptpos::WIRE_GOSUB_U8;
use crate::scriptpos::WIRE_GOSUB_U16;
impl ScriptPos {
    pub fn decode(blob: &[u8]) -> Result<Self, String> {
        if blob.len() == 8 && blob != MAGIC {
            return Err(
                "SCRIPTPOS: legacy-kernel 8-byte blob is incompatible; use the 0.495 engine string or regenerate the save".into(),
            );
        }
        Self::decode_for_wire(blob, WIRE_GOSUB_U8).map(|(sp, _)| sp)
    }

    pub fn decode_for_wire(blob: &[u8], preferred: ScriptPosWire) -> Result<(Self, Option<ScriptPosWire>), String> {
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
