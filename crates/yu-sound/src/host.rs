use std::sync::Arc;
use std::sync::Mutex;

use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::SoundHost as SoundHostTrait;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

use crate::error;
use crate::error::code;
use crate::state::QueryField;
use crate::state::SoundCommand;
use crate::state::SoundState;

#[derive(Clone)]
pub struct SoundHost {
    state: Arc<Mutex<SoundState>>,
    yscm: YscmTable,
}

impl SoundHost {
    pub fn new(state: Arc<Mutex<SoundState>>, yscm: YscmTable) -> Self {
        Self { state, yscm }
    }

    pub fn state(&self) -> Arc<Mutex<SoundState>> {
        self.state.clone()
    }

    fn args_of<'a>(&'a self, ev: &'a VmEvent) -> Vec<(std::borrow::Cow<'a, str>, &'a Value)> {
        ev.domain_args(&self.yscm)
            .map_or_default(|args| args.into_iter().map(|a| (a.name, a.value)).collect())
    }
}

impl SoundHostTrait for SoundHost {
    fn resident_bytes(&self) -> usize {
        SoundState::try_lock(&self.state).map_or(0, |state| state.resident_bytes())
    }

    fn apply_event(&mut self, ev: &VmEvent) {
        match ev {
            VmEvent::FrameStart { frame } => {
                if let Some(mut state) = SoundState::try_lock(&self.state) {
                    state.set_frame(*frame);
                }
            }
            VmEvent::DomainCall {
                domain: Domain::Sound,
                name,
                ..
            } => {
                let args = self.args_of(ev);
                match name.as_str() {
                    "SOUND" => {
                        let mut cmd = SoundCommand::default();
                        for (pname, value) in &args {
                            match pname.as_ref() {
                                "ID" => match value {
                                    Value::Str(s) => cmd.id.clone_from(s),
                                    _ => arg_type(&self.state, "ID", value),
                                },
                                "FILE" => {
                                    cmd.file_present = true;
                                    match value {
                                        Value::Str(s) => cmd.file = Some(s.clone()),
                                        _ => arg_type(&self.state, "FILE", value),
                                    }
                                }
                                "E" => cmd.e = number(value),
                                "PLAY" => cmd.play = number(value),
                                "PAUSE" => cmd.pause = number(value),
                                "FADE" => cmd.fade = number(value),
                                "START" => cmd.start = number(value),
                                "RESTART" => cmd.restart = number(value),
                                "END" => cmd.end = number(value),
                                "LOOP" => cmd.loop_ = number(value),
                                "VOLUME" => cmd.volume = number(value),
                                "PAN" => cmd.pan = number(value),
                                "PITCH" => cmd.pitch = number(value),

                                _ => {}
                            }
                        }
                        SoundState::lock(&self.state).apply_sound(&cmd);
                    }
                    "SOUNDEND" => {
                        let id = args
                            .iter()
                            .find(|(n, _)| n.as_ref() == "ID")
                            .and_then(|(_, v)| match v {
                                Value::Str(s) => Some(s.clone()),
                                _ => None,
                            });
                        if let Some(id) = id {
                            SoundState::lock(&self.state).apply_soundend(&id);
                        }
                    }

                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn advance(&mut self, now_ms: u32) {
        if let Some(mut state) = SoundState::try_lock(&self.state) {
            state.advance(now_ms);
        }
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, Diag> {
        if command != "SOUNDINFO" {
            return Err(error::recoverable(
                code::COMMAND_UNIMPLEMENTED,
                format!("SoundHost does not support query {command}"),
            ));
        }

        let decl = self.yscm.index_of("SOUNDINFO").and_then(|i| self.yscm.command(i as u8));
        let name_of =
            |slot: u8| -> Option<&str> { decl.and_then(|c| c.params.get(usize::from(slot)).map(|p| p.name.as_str())) };
        let mut id: Option<Vec<u8>> = None;
        let mut fields: Vec<QueryField> = Vec::new();
        for a in args {
            let Some(name) = name_of(a.slot) else {
                continue;
            };
            match name {
                "ID" => {
                    if let Value::Str(s) = &a.value {
                        id = Some(s.clone());
                    }
                }
                "LET" => {}
                other => {
                    if let Some(f) = QueryField::from_name(other) {
                        let on = a.value.as_f64().is_some_and(|n| n != 0.0);
                        if on {
                            fields.push(f);
                        }
                    }
                }
            }
        }
        let Some(id) = id else {
            return Err(error::recoverable(code::ARG_MISSING, "SOUNDINFO missing ID"));
        };
        SoundState::lock(&self.state).query(&id, &fields)
    }
}

fn number(v: &Value) -> Option<i64> {
    v.as_f64().map(|n| n.round() as i64)
}

fn arg_type(state: &Arc<Mutex<SoundState>>, name: &str, v: &Value) {
    SoundState::lock(state).report_arg_type(name, v);
}
