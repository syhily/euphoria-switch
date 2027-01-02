use yu_model::value::ElemType;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::cp932_lossy;

impl Vm {
    pub(crate) fn op_taskinfo(
        &mut self,
        st: &ExecState,
        task: &crate::task::TaskNode,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let names = std::rc::Rc::clone(&cmd.param_names);
        let mut id: Option<String> = None;
        let mut target: Option<yu_model::expr::LValue> = None;

        let mut present: smallvec::SmallVec<[u8; 16]> = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            match names.get(usize::from(w.rec.kind)).map(String::as_str) {
                Some("ID") => {
                    if let Value::Str(bytes) = self.eval_window(st, w)? {
                        id = Some(cp932_lossy(&bytes));
                    }
                }
                Some("LET") => target = Some(self.eval_lvalue_window(st, w)?),
                _ => {
                    self.eval_window(st, w)?;
                    present.push(w.rec.kind);
                }
            }
        }

        let id = id.unwrap_or_else(|| task.id.clone());

        let node_facts = self
            .cursor
            .task_view()
            .iter()
            .find(|n| n.id == id && !n.finished)
            .map(|n| (n.enabled, n.active, n.priority));

        let Some((enabled, active, priority)) = node_facts else {
            if let Some(t) = &target {
                match self.taskinfo_default(t) {
                    Some(v) => self.write_target(st, t, &v)?,

                    None => {
                        self.write_target(st, t, &Value::Int(0))?;
                    }
                }
            }
            return Ok(StepOutcome::Continue);
        };

        const ORDER: [&str; 16] = [
            "EXIST",
            "E",
            "A",
            "Z",
            "FILE",
            "FILE0",
            "LINE",
            "LINE0",
            "TEXTLINE",
            "NEXTVOICE",
            "IFNEST",
            "GOSUBNEST",
            "LOOPNEST",
            "FILENO",
            "FILENO0",
            "SCRIPTPOS",
        ];

        let mut best: Option<usize> = None;
        for &slot in &present {
            let Some(name) = names.get(usize::from(slot)).map(String::as_str) else {
                continue;
            };
            if let Some(pos) = ORDER.iter().position(|q| *q == name) {
                best = Some(best.map_or(pos, |cur| cur.min(pos)));
            }
        }
        let Some(query) = best.map(|pos| ORDER[pos]) else {
            for &slot in &present {
                match names.get(usize::from(slot)).map(String::as_str) {
                    Some(name) => {
                        if !ORDER.contains(&name) {
                            self.report_aligned_stub(
                                &format!("TASKINFO[{name}]"),
                                "474 TASKINFO has no branch for this query slot; official no-op (no LET write)",
                            );
                        }
                    }
                    None => {
                        self.report_aligned_stub(
                            &format!("TASKINFO[#{slot}]"),
                            "474 TASKINFO has no branch for this query slot; official no-op (no LET write)",
                        );
                    }
                }
            }
            return Ok(StepOutcome::Continue);
        };
        let is_self = id == task.id;

        let facts = {
            let exec: Option<&ExecState> = if is_self {
                Some(st)
            } else {
                self.exec_frames.exec_of(&id)
            };
            match exec {
                Some(exec) => TaskinfoFacts {
                    sid: exec.script_id,
                    pc: exec.pc,

                    origin: exec
                        .frames
                        .get(1)
                        .map_or((exec.script_id, exec.pc), |f| (f.return_script, f.return_pc)),
                    text_line: exec.text_line,
                    next_voice: exec.next_voice,
                    if_nest: exec.if_stack.len() as i64,
                    gosub_nest: exec.frames.len().saturating_sub(1) as i64,
                    loop_nest: exec.loops.len() as i64,
                },
                None => TaskinfoFacts::default(),
            }
        };
        let value = match query {
            "EXIST" => Value::Int(1),
            "E" => Value::Int(enabled as i64),

            "A" => Value::Int(active as i64),
            "Z" => Value::Int(priority),

            "FILE" => Value::Str(self.script_path_bytes(facts.sid)),
            "FILENO" => Value::Int(i64::from(facts.sid)),

            "LINE" => Value::Int(self.script_line(facts.sid, facts.pc)),

            "FILE0" => Value::Str(self.script_path_bytes(facts.origin.0)),
            "FILENO0" => Value::Int(i64::from(facts.origin.0)),
            "LINE0" => Value::Int(self.script_line(facts.origin.0, facts.origin.1)),

            "TEXTLINE" => Value::Int(facts.text_line),
            "NEXTVOICE" => Value::Int(facts.next_voice),
            "IFNEST" => Value::Int(facts.if_nest),
            "GOSUBNEST" => Value::Int(facts.gosub_nest),
            "LOOPNEST" => Value::Int(facts.loop_nest),

            "SCRIPTPOS" => {
                let exec = if is_self {
                    Some(st)
                } else {
                    self.exec_frames.exec_of(&id)
                };
                self.scriptpos_value(exec, facts.sid, facts.pc)?
            }
            _ => unreachable!("ORDER covers every branch"),
        };
        if let Some(t) = &target {
            self.write_taskinfo_value(st, t, query, &value)?;

            let scriptpos_present = names
                .iter()
                .position(|n| n == "SCRIPTPOS")
                .and_then(|i| u8::try_from(i).ok())
                .is_some_and(|slot| present.contains(&slot));
            if query == "FILENO0" && scriptpos_present {
                let blob = {
                    let exec = if is_self {
                        Some(st)
                    } else {
                        self.exec_frames.exec_of(&id)
                    };
                    self.scriptpos_value(exec, facts.sid, facts.pc)?
                };
                self.write_taskinfo_value(st, t, "SCRIPTPOS", &blob)?;
            }
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn taskinfo_default(&self, target: &yu_model::expr::LValue) -> Option<Value> {
        let (ty, _) = self.var_shape(target.var)?;
        Some(match ty {
            ElemType::Int => Value::Int(0),
            ElemType::Float => Value::Float(0.0),
            ElemType::Str => Value::Str(Vec::new()),
        })
    }
}

#[derive(Default)]
pub(crate) struct TaskinfoFacts {
    pub(crate) sid: u32,
    pub(crate) pc: u32,
    pub(crate) origin: (u32, u32),
    pub(crate) text_line: i64,
    pub(crate) next_voice: i64,
    pub(crate) if_nest: i64,
    pub(crate) gosub_nest: i64,
    pub(crate) loop_nest: i64,
}
