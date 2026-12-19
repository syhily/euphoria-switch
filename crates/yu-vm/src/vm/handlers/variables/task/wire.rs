use yu_model::scriptpos;
use yu_model::value::Value;

use crate::vm::ExecState;
use crate::vm::GosubFrame;
use crate::vm::IfFrame;
use crate::vm::LoopFrame;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn scriptpos_value(&self, exec: Option<&ExecState>, sid: u32, pc: u32) -> Result<Value, VmError> {
        Ok(Value::Str(self.encode_scriptpos(exec, sid, pc)?))
    }

    pub(crate) fn scriptpos_wire_to_pc(&self, mut sp: scriptpos::ScriptPos, sid: u32) -> scriptpos::ScriptPos {
        let to_pc = |script_sid: u32, offset: u32| -> u32 {
            self.tables
                .script(script_sid)
                .and_then(|s| s.pc_covering_code_offset(offset))
                .unwrap_or(offset)
        };
        sp.pc = to_pc(sid, sp.pc);
        for e in &mut sp.if_entries {
            e.entry_pc = to_pc(sid, e.entry_pc);
            e.end_pc = to_pc(sid, e.end_pc);
        }
        for e in &mut sp.gosub_entries {
            e.return_pc = to_pc(e.return_script as u32, e.return_pc);
        }
        for e in &mut sp.loop_entries {
            e.body_pc = to_pc(sid, e.body_pc);
            e.end_pc = to_pc(sid, e.end_pc);
        }
        sp
    }

    pub(crate) fn apply_scriptpos(exec: &mut ExecState, sp: scriptpos::ScriptPos, sid: u32) {
        let base_a = sp.if_entries.len() as u8;
        exec.script_id = sid;
        exec.pc = sp.pc;
        exec.base_a = base_a;
        exec.text_line = i64::from(sp.text_line as i32);
        exec.if_stack = sp
            .if_entries
            .iter()
            .enumerate()
            .map(|(i, e)| IfFrame {
                entry_pc: e.entry_pc,
                end_pc: e.end_pc,

                base_a: i as u8,
                loop_depth: e.loop_depth as usize,
            })
            .collect();
        exec.loops = sp
            .loop_entries
            .iter()
            .map(|e| LoopFrame {
                body_pc: e.body_pc,
                end_pc: e.end_pc,
                limit: e.limit,
                counter: e.counter,
                if_depth: e.if_depth as usize,
                base_a: e.if_depth,
            })
            .collect();
        exec.frames.clear();
        exec.frames.push(Box::new(GosubFrame::new(sid, sp.pc, base_a)));
        for e in &sp.gosub_entries {
            let mut f = Box::new(GosubFrame::new(e.return_script as u32, e.return_pc, e.if_depth));
            f.if_depth = e.if_depth as usize;
            f.loop_depth = e.loop_depth as usize;
            exec.frames.push(f);
        }
    }
}
