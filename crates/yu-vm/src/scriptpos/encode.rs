use super::reader::push_byte;
use crate::scriptpos::GosubCount;
use crate::scriptpos::MAGIC;
use crate::scriptpos::MAX_SCRIPT_NAME;
use crate::scriptpos::ScriptPos;
use crate::scriptpos::ScriptPosWire;
use crate::scriptpos::WIRE_GOSUB_U8;
use crate::scriptpos::push_u32;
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
}
