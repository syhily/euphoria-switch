use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::scriptpos;

use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn encode_scriptpos(&self, exec: Option<&ExecState>, sid: u32, pc: u32) -> Result<Vec<u8>, VmError> {
        let fallback;
        let exec = match exec {
            Some(e) => e,
            None => {
                fallback = ExecState::new(sid, pc);
                &fallback
            }
        };
        let sid = exec.script_id;
        let name = u16::try_from(sid)
            .ok()
            .and_then(|s| self.tables().boot.scripts.path_of(s))
            .map(|p| p.to_vec())
            .ok_or_else(|| -> VmError {
                diag::fatal(
                    code::rt::SCRIPT_POS,
                    Boundary::Script,
                    format!("SCRIPTPOS: script id {sid} is not in the yst_list name table"),
                )
                .into()
            })?;

        let to_code = |script_sid: u32, pc: u32| -> u32 {
            self.tables
                .script(script_sid)
                .and_then(|s| s.code_offset_at(pc as usize))
                .unwrap_or(pc)
        };
        let sp = scriptpos::ScriptPos {
            if_entries: exec
                .if_stack
                .iter()
                .map(|f| scriptpos::IfEntry {
                    loop_depth: f.loop_depth as u8,
                    entry_pc: to_code(sid, f.entry_pc),
                    end_pc: to_code(sid, f.end_pc),
                })
                .collect(),
            gosub_entries: exec
                .frames
                .iter()
                .skip(1)
                .map(|f| scriptpos::GosubEntry {
                    if_depth: f.if_depth as u8,
                    loop_depth: f.loop_depth as u8,
                    return_pc: to_code(f.return_script, f.return_pc),
                    return_script: f.return_script as u16,
                })
                .collect(),
            loop_entries: exec
                .loops
                .iter()
                .map(|f| scriptpos::LoopEntry {
                    if_depth: f.if_depth as u8,
                    body_pc: to_code(sid, f.body_pc),
                    end_pc: to_code(sid, f.end_pc),
                    counter: f.counter,
                    limit: f.limit,
                })
                .collect(),
            text_line: exec.text_line as i32 as u32,
            pc: to_code(sid, exec.pc),
            script_name: name,
            tail_byte: 0,
        };

        sp.encode_with_wire(self.scriptpos_wire())
            .map_err(|e| -> VmError { diag::fatal(code::rt::SCRIPT_POS, Boundary::Script, e).into() })
    }
}
