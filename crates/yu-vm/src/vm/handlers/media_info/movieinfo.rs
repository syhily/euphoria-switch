use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_movieinfo(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let params: &[String] = &cmd.param_names;
        let mut targets: Vec<yu_model::expr::LValue> = Vec::new();
        let mut event_args: Vec<ArgValue> = Vec::new();
        let mut flags: smallvec::SmallVec<[&str; 8]> = smallvec::SmallVec::new();

        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params.get(usize::from(w.rec.kind)).map_or("", String::as_str);
            if pname == "LET" {
                let lv = self.eval_lvalue_window(st, w)?;
                let var = self.canonical_var(lv.var);
                if let Ok(v) = self.read_var(st, var, &lv.indices) {
                    event_args.push(ArgValue::with_ref(w.rec.kind, v, var));
                }
                targets.push(lv);
                continue;
            }

            flags.push(pname);
            if let Ok(v) = self.eval_window(st, w) {
                event_args.push(ArgValue::new(w.rec.kind, v));
            }
        }
        self.emit_domain(Domain::Movie, cmd.name.clone(), event_args);
        if targets.is_empty() {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "MOVIEINFO missing the LET target".to_string(),
            ));
            return Ok(StepOutcome::Continue);
        }

        let Some(flag) = ["PLAY", "X", "Y", "SX", "SY", "VOLUME"]
            .into_iter()
            .find(|name| flags.contains(name))
        else {
            return Ok(StepOutcome::Continue);
        };
        let value = match flag {
            "PLAY" => Value::Int(i64::from(self.movie_playing())),
            "X" => Value::Int(self.media.movie.geometry.x.round() as i64),
            "Y" => Value::Int(self.media.movie.geometry.y.round() as i64),
            "SX" => Value::Int(self.media.movie.geometry.sx.round() as i64),
            "SY" => Value::Int(self.media.movie.geometry.sy.round() as i64),
            _ => Value::Int(self.media.movie.volume),
        };
        for t in &targets {
            self.write_target(st, t, &value)?;
        }
        Ok(StepOutcome::Continue)
    }
}
