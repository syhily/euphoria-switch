use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;

impl Vm {
    pub(crate) fn eval_arg_windows(&mut self, st: &mut ExecState, cmd: &Cmd) -> Vec<ArgValue> {
        let mut args = Vec::with_capacity(cmd.windows.len());
        self.eval_arg_windows_into(st, cmd, &mut args);
        args
    }

    pub(crate) fn eval_arg_windows_into(&mut self, st: &ExecState, cmd: &Cmd, args: &mut Vec<ArgValue>) {
        args.clear();
        let ref_name = Self::reference_slot_names(&cmd.name);
        let ref_slots: smallvec::SmallVec<[u8; 4]> = ref_name
            .map(|want| {
                self.tables()
                    .boot
                    .yscm
                    .command(cmd.opcode)
                    .map(|c| {
                        c.params
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| p.name == want)
                            .map(|(i, _)| i as u8)
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default();

        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }

            if w.eval_fails {
                continue;
            }
            if ref_slots.contains(&w.rec.kind)
                && let Ok(lv) = self.eval_lvalue_window(st, w)
            {
                let var = self.canonical_var(lv.var);
                if let Ok(v) = self.read_var(st, var, &lv.indices) {
                    args.push(ArgValue::with_ref(w.rec.kind, v, var));
                    continue;
                }
            }
            if let Ok(v) = self.eval_window(st, w) {
                let comp = w.rec.slot >> 8;

                if matches!(comp, 3 | 4) && cmd.name != "CG" {
                    self.report_unimplemented_variant(
                        &cmd.name,
                        "compound",
                        "compound *= /= on a command argument needs the live property                          (0x426f14); the argument is skipped",
                    );
                    continue;
                }
                let (value, offset) = compose_window_arg(comp, v);
                let mut arg = ArgValue::new(w.rec.kind, value);
                arg.offset = offset;
                arg.compound = comp as u8;
                args.push(arg);
            }
        }
    }
}

pub fn compose_window_arg(comp: u16, value: Value) -> (Value, bool) {
    let value = if comp == 2 {
        match value {
            Value::Int(n) => Value::Int(n.wrapping_neg()),
            Value::Float(f) => Value::Float(-f),
            other => other,
        }
    } else {
        value
    };
    (value, matches!(comp, 1 | 2))
}
