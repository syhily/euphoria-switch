use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::task::Effect;
use crate::task::StepOutcome;
use crate::task::TaskSeed;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::cp932_lossy;
use crate::vm::handlers::variables::varinfo::family_index;

impl Vm {
    pub(crate) fn op_task(
        &mut self,
        st: &mut ExecState,
        task: &crate::task::TaskNode,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let mut id: Option<String> = None;
        let mut enabled = true;
        let mut active = true;

        let mut enabled_param = false;
        let mut active_param = false;
        let mut priority: i64 = 1;
        let mut label: Option<yu_model::tables::Label> = None;

        let names = std::rc::Rc::clone(&cmd.param_names);
        let mut tints = [0i64; 16];
        let mut tflts = [0f64; 16];
        let mut tstrs: [Vec<u8>; 16] = std::array::from_fn(|_| Vec::new());

        let mut script_pos: Option<Vec<u8>> = None;

        let mut request_restart = false;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }

            let pname = names.get(usize::from(w.rec.kind)).map(String::as_str);
            match pname {
                Some("ID") => {
                    if let Value::Str(bytes) = self.eval_window(st, w)? {
                        id = Some(cp932_lossy(&bytes));
                    }
                }
                Some("E") => {
                    enabled = self.eval_window(st, w)?.as_int().unwrap_or(1) != 0;
                    enabled_param = true;
                }

                Some("A") => {
                    active = self.eval_window(st, w)?.as_int().unwrap_or(1) != 0;
                    active_param = true;
                }
                Some("Z") => priority = self.eval_window(st, w)?.as_int().unwrap_or(1),

                Some("SCRIPTPOS") => {
                    if let Value::Str(bytes) = self.eval_window(st, w)? {
                        script_pos = Some(bytes);
                    }
                }

                Some("#" | "") => {
                    if let Value::Str(bytes) = self.eval_window(st, w)? {
                        label = Some(self.find_label(&bytes).ok_or_else(|| {
                            diag::fatal(
                                code::rt::LABEL,
                                Boundary::Script,
                                format!("TASK entry label does not exist: {}", cp932_lossy(&bytes)),
                            )
                        })?);
                    }
                }
                Some(name) if name.starts_with("TINT") => {
                    if let Some(i) = family_index(name, "TINT") {
                        tints[i] = self.eval_window(st, w)?.as_int().unwrap_or(0);
                    }
                }
                Some(name) if name.starts_with("TFLT") => {
                    if let Some(i) = family_index(name, "TFLT") {
                        tflts[i] = self.eval_window(st, w)?.as_f64().unwrap_or(0.0);
                    }
                }
                Some(name) if name.starts_with("TSTR") => {
                    if let Some(i) = family_index(name, "TSTR")
                        && let Value::Str(bytes) = self.eval_window(st, w)? {
                            tstrs[i] = bytes;
                        }
                }

                Some("RESTART") => {
                    let on = self.eval_window(st, w)?.as_int().unwrap_or(0) != 0;
                    if on {
                        request_restart = true;
                    }
                }

                Some("TEXTPOS") => {
                    let _ = self.eval_window(st, w)?;
                }
                other => {
                    return Err(diag::unimplemented(
                        code::rt::CMD_UNIMPLEMENTED,
                        Boundary::Script,
                        format!(
                            "TASK argument `{}` (slot {}) is not implemented (474 TASK handler has no branch for that slot)",
                            other.unwrap_or("<not in the project ysc table>"),
                            w.rec.kind
                        ),
                    )
                    .into())
                }
            }
        }

        let target_id = id.unwrap_or_else(|| task.id.clone());

        let decoded = match script_pos {
            Some(bytes) => Some(self.decode_scriptpos_compat(&bytes)?),
            None => None,
        };
        let mut decoded_pos = decoded.as_ref().map(|(sp, _)| sp.clone());
        let decoded_sid = decoded.as_ref().and_then(|(_, sid)| *sid);
        match label {
            Some(label) => {
                if target_id != task.id || label.script_id as u32 != st.script_id {
                    self.ensure_script(label.script_id as u32)?;
                }
                let seed = TaskSeed {
                    id: target_id,
                    script_id: label.script_id as u32,
                    pc: label.pc,
                    enabled,
                    active,
                    priority,
                    main: false,
                };
                let mut fresh = ExecState::new(seed.script_id, seed.pc);
                fresh.task_ints = tints;
                fresh.task_floats = tflts;
                fresh.task_strs.clone_from(&tstrs);
                if seed.id == task.id {
                    fresh.text_line = st.text_line;
                    fresh.next_voice = st.next_voice;
                    if let (Some(sp), Some(sid)) = (decoded_pos.take(), decoded_sid) {
                        Self::apply_scriptpos(&mut fresh, sp, sid);
                    }
                    *st = fresh;
                } else {
                    if let Some(old) = self.exec.get(&seed.id) {
                        fresh.text_line = old.text_line;
                        fresh.next_voice = old.next_voice;
                    }
                    if let (Some(sp), Some(sid)) = (decoded_pos.take(), decoded_sid) {
                        Self::apply_scriptpos(&mut fresh, sp, sid);
                    }
                    self.exec.insert(seed.id.clone(), Box::new(fresh));
                }
                self.emit(VmEvent::TaskSpawn {
                    frame: self.frame(),
                    id: seed.id.clone(),
                    script: seed.script_id,
                    pc: seed.pc,
                    enabled,
                    main: false,
                });
                self.push_effect(Effect::SpawnTask(seed));
            }
            None => {
                if let (Some(sp), Some(sid)) = (decoded_pos.take(), decoded_sid) {
                    if target_id == task.id {
                        Self::apply_scriptpos(st, sp, sid);
                    } else if let Some(target_st) = self.exec.get_mut(&target_id) {
                        Self::apply_scriptpos(target_st, sp, sid);
                    } else if self.task_view().iter().any(|n| n.id == target_id && !n.finished) {
                        let mut fresh = ExecState::new(sid, sp.pc);
                        Self::apply_scriptpos(&mut fresh, sp, sid);
                        self.exec.insert(target_id.clone(), Box::new(fresh));
                    } else {
                        return Err(diag::fatal(
                            code::rt::TASK,
                            Boundary::Script,
                            format!("TASK SCRIPTPOS: target task `{target_id}` does not exist"),
                        )
                        .into());
                    }
                }

                if enabled_param {
                    self.push_effect(Effect::SetEnabled(target_id.clone(), enabled));
                }
                if active_param {
                    self.push_effect(Effect::SetActive(target_id, active));
                }
            }
        }
        if request_restart {
            self.push_effect(Effect::RequestExtraFrame);
        }
        Ok(StepOutcome::Continue)
    }
}
