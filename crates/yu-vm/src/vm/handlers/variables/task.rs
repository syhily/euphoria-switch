mod encode;
mod handler;
mod taskinfo;
mod wire;

use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::scriptpos;
use yu_model::value::ElemType;
use yu_model::value::Value;

use crate::task::Effect;
use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::helpers::cp932_lossy;

impl Vm {
    pub(crate) fn op_taskend(
        &mut self,
        st: &ExecState,
        task: &crate::task::TaskNode,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let mut id: Option<String> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            if w.rec.kind == 0
                && let Value::Str(bytes) = self.eval_window(st, w)?
            {
                id = Some(cp932_lossy(&bytes));
            }
        }
        let target = id.unwrap_or_else(|| task.id.clone());
        if target == task.id {
            return Ok(StepOutcome::Finish);
        }
        self.push_effect(Effect::FinishTask(target));
        Ok(StepOutcome::Continue)
    }
    pub(crate) fn decode_scriptpos(&self, blob: &[u8]) -> Result<scriptpos::ScriptPos, VmError> {
        scriptpos::ScriptPos::decode_for_wire(blob, self.scriptpos_wire())
            .map(|(sp, _)| sp)
            .map_err(|e| -> VmError { diag::fatal(code::rt::SCRIPT_POS, Boundary::Script, e).into() })
    }
    pub(crate) fn decode_scriptpos_compat(&self, bytes: &[u8]) -> Result<(scriptpos::ScriptPos, Option<u32>), VmError> {
        if bytes.len() == 8 && bytes != scriptpos::MAGIC.as_slice() {
            let sid = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            let pc = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            let known = u16::try_from(sid)
                .ok()
                .and_then(|s| self.tables().boot.scripts.path_of(s))
                .is_some();
            if !known {
                return Err(diag::fatal(
                    code::rt::SCRIPT_POS,
                    Boundary::Script,
                    format!("SCRIPTPOS: the legacy-kernel blob's script id {sid} is not in the yst_list manifest"),
                )
                .into());
            }

            return Ok((
                scriptpos::ScriptPos {
                    pc,
                    ..Default::default()
                },
                Some(sid),
            ));
        }
        let sp = self.decode_scriptpos(bytes)?;
        let sid = self.script_id_by_path(&sp.script_name)?;
        Ok((self.scriptpos_wire_to_pc(sp, sid), Some(sid)))
    }
    pub(crate) fn script_id_by_path(&self, name: &[u8]) -> Result<u32, VmError> {
        self.tables()
            .boot
            .scripts
            .entries
            .iter()
            .find(|e| e.path.as_slice() == name)
            .map(|e| e.index)
            .ok_or_else(|| -> VmError {
                diag::fatal(
                    code::rt::SCRIPT_POS,
                    Boundary::Script,
                    format!(
                        "SCRIPTPOS: script name not in the yst_list manifest: {}",
                        cp932_lossy(name)
                    ),
                )
                .into()
            })
    }
    pub(crate) fn script_line(&self, sid: u32, pc: u32) -> i64 {
        self.tables
            .script(sid)
            .and_then(|s| s.source_position(pc.saturating_sub(1) as usize))
            .map(|v| v as i64)
            .unwrap_or(-1)
    }
    pub(crate) fn script_path_bytes(&self, sid: u32) -> Vec<u8> {
        u16::try_from(sid)
            .ok()
            .and_then(|s| self.tables().boot.scripts.path_of(s))
            .map(|p| p.to_vec())
            .unwrap_or_default()
    }
    pub(crate) fn write_taskinfo_value(
        &mut self,
        st: &ExecState,
        target: &yu_model::expr::LValue,
        query: &str,
        value: &Value,
    ) -> Result<(), VmError> {
        if target.var.id < self.sys_count {
            return self.write_target(st, target, value);
        }
        let Some((ty, _)) = self.var_shape(target.var) else {
            return self.write_target(st, target, value);
        };
        let compatible = match value {
            Value::Str(_) => matches!(ty, ElemType::Str),
            Value::Int(_) | Value::Float(_) => matches!(ty, ElemType::Int | ElemType::Float),
        };
        if compatible {
            self.write_target(st, target, value)?;
        } else {
            let key = format!("{query}:{ty:?}");
            if self.taskinfo_type_reported.insert(key) {
                self.report(diag::recoverable(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    format!("TASKINFO[{query}] LET target type {ty:?} disagrees with the query value type; the engine does not write"),
                ));
            }
        }
        Ok(())
    }
}
