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
    pub(crate) fn movie_int_arg(&self, params: &[String], args: &[ArgValue], name: &str) -> Option<i64> {
        let slot = params.iter().position(|p| p == name)?;
        args.iter()
            .find(|a| usize::from(a.slot) == slot)
            .and_then(|a| match &a.value {
                Value::Int(v) => Some(*v),
                Value::Float(v) => Some(v.round() as i64),
                _ => None,
            })
    }

    pub(crate) fn movie_float_arg(&self, params: &[String], args: &[ArgValue], name: &str) -> Option<f64> {
        let slot = params.iter().position(|p| p == name)?;
        args.iter()
            .find(|a| usize::from(a.slot) == slot)
            .and_then(|a| match &a.value {
                Value::Int(v) => Some(*v as f64),
                Value::Float(v) => Some(*v),
                _ => None,
            })
    }

    pub(crate) fn movie_playing(&mut self) -> bool {
        match self.hosts.movie_host.as_mut() {
            Some(host) => host.is_playing(),
            None => self.media.movie.playing,
        }
    }

    pub(crate) fn op_movie(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let args = self.eval_arg_windows(st, cmd);
        let params: &[String] = &cmd.param_names;

        let geometry = yu_model::event::MovieGeometry {
            x: self.movie_float_arg(params, &args, "X").unwrap_or(0.0),
            y: self.movie_float_arg(params, &args, "Y").unwrap_or(0.0),
            sx: self.movie_float_arg(params, &args, "SX").unwrap_or(0.0),
            sy: self.movie_float_arg(params, &args, "SY").unwrap_or(0.0),
        };
        self.media.movie.geometry = geometry;
        if let Some(host) = self.hosts.movie_host.as_mut() {
            host.set_geometry(geometry);
        }

        if let Some(slot) = params.iter().position(|p| p == "FILE") {
            let file = args
                .iter()
                .find(|a| usize::from(a.slot) == slot)
                .and_then(|a| match &a.value {
                    Value::Str(bytes) if !bytes.is_empty() => Some(bytes),
                    _ => None,
                });
            if let Some(file) = file {
                match self.probe_movie_codec(file) {
                    yu_format::movie::mpeg::MovieCodec::Missing => {
                        self.report(diag::recoverable(
                            code::rt::MOVIE_FILE,
                            Boundary::Script,
                            format!(
                                "the MOVIE movie does not exist or is unreadable: {}",
                                String::from_utf8_lossy(file)
                            ),
                        ));
                    }
                    _ => {
                        self.media.movie.file = Some(file.clone());
                        self.media.movie.playing = false;
                        let streamed = self.open_asset_reader(file);
                        let resident = if streamed.is_some() {
                            None
                        } else {
                            self.open_asset(file)
                        };
                        if let Some(host) = self.hosts.movie_host.as_mut() {
                            let result = if let Some((reader, len)) = streamed {
                                host.open_reader(file, reader, len)
                            } else if let Some(bytes) = resident {
                                host.open_owned(file, bytes)
                            } else {
                                Err(diag::recoverable(
                                    code::rt::MOVIE_FILE,
                                    Boundary::Script,
                                    format!("MOVIE movie read failed: {}", String::from_utf8_lossy(file)),
                                ))
                            };
                            if let Err(d) = result {
                                let d = self.locate(d);
                                self.report(d);
                            }
                        }
                    }
                }
            }
        }

        if let Some(volume) = self.movie_int_arg(params, &args, "VOLUME") {
            self.media.movie.volume = volume;
            if let Some(host) = self.hosts.movie_host.as_mut() {
                host.set_volume(volume);
            }
        }

        if let Some(play) = self.movie_int_arg(params, &args, "PLAY") {
            let playing = play != 0;
            self.media.movie.playing = playing;
            if let Some(host) = self.hosts.movie_host.as_mut()
                && let Err(d) = host.set_playing(playing)
            {
                let d = self.locate(d);
                self.report(d);
            }
        }
        self.emit_domain(Domain::Movie, cmd.name.clone(), args);
        Ok(StepOutcome::Continue)
    }
}
