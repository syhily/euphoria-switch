use yu_diag::Boundary;
use yu_format::source::ReadSeek;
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
    pub(crate) fn probe_movie_codec(&mut self, file: &[u8]) -> yu_format::movie::mpeg::MovieCodec {
        match self.open_asset_prefix(file, yu_format::movie::mpeg::PROBE_BYTES) {
            Some(bytes) => {
                let head = &bytes[..bytes.len().min(yu_format::movie::mpeg::PROBE_BYTES)];
                yu_format::movie::mpeg::probe_codec(head)
            }
            None => yu_format::movie::mpeg::MovieCodec::Missing,
        }
    }

    pub(crate) fn op_movieend(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let args = self.eval_arg_windows(st, cmd);
        self.emit_domain(Domain::Movie, cmd.name.clone(), args);
        if let Some(host) = self.hosts.movie_host.as_mut() {
            host.close();
        }
        self.media.movie.file = None;
        self.media.movie.playing = false;
        self.media.movie.volume = 256;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_ymv(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let args = self.eval_arg_windows(st, cmd);

        let file_slot = self
            .tables()
            .boot
            .yscm
            .command(cmd.opcode)
            .and_then(|c| c.params.iter().position(|p| p.name == "FILE"))
            .map(|i| i as u8);
        if let Some(slot) = file_slot {
            let key = args.iter().find(|a| a.slot == slot).and_then(|a| match &a.value {
                Value::Str(bytes) if !bytes.is_empty() => Some(bytes.clone()),
                _ => None,
            });
            if let Some(key) = key {
                match self.resolve_movie_meta(&key) {
                    Some(info) => {
                        if let Some(host) = self.hosts.graphics_host.as_mut() {
                            host.note_movie(&key, info);
                        }
                    }
                    None => {
                        self.report(diag::recoverable(
                            code::rt::MOVIE_ASSET,
                            Boundary::Script,
                            format!(
                                "the YMV movie `{}` is unavailable (asset missing or not YSMV); the layer is unchanged",
                                String::from_utf8_lossy(&key)
                            ),
                        ));
                    }
                }
            }
        }
        self.emit_domain(Domain::Movie, cmd.name.clone(), args);
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn open_asset(&self, path: &[u8]) -> Option<Vec<u8>> {
        let lookup = yu_vfs::LookupKey::new(path).ok()?;
        match self.src.open(&lookup) {
            Ok(bytes) => Some(bytes),
            Err(_) => self.aux.as_ref().and_then(|aux| aux.open(&lookup).ok()),
        }
    }

    pub(crate) fn open_asset_reader(&self, path: &[u8]) -> Option<(Box<dyn ReadSeek>, u64)> {
        let lookup = yu_vfs::LookupKey::new(path).ok()?;
        let reader = self
            .src
            .open_reader(&lookup)
            .or_else(|| self.aux.as_ref().and_then(|aux| aux.open_reader(&lookup)))?;
        let len = self
            .src
            .file_len(&lookup)
            .or_else(|| self.aux.as_ref().and_then(|aux| aux.file_len(&lookup)))?;
        Some((reader, len))
    }

    pub(crate) fn open_asset_prefix(&self, path: &[u8], max: usize) -> Option<Vec<u8>> {
        let lookup = yu_vfs::LookupKey::new(path).ok()?;
        match self.src.open_prefix(&lookup, max) {
            Ok(bytes) => Some(bytes),
            Err(_) => self.aux.as_ref().and_then(|aux| aux.open_prefix(&lookup, max).ok()),
        }
    }

    pub(crate) fn op_soundinfo(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let params: &[String] = &cmd.param_names;
        let mut targets: Vec<yu_model::expr::LValue> = Vec::new();
        let mut event_args: Vec<ArgValue> = Vec::new();
        let mut query_args: Vec<ArgValue> = Vec::new();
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
            if let Ok(v) = self.eval_window(st, w) {
                event_args.push(ArgValue::new(w.rec.kind, v.clone()));
                query_args.push(ArgValue::new(w.rec.kind, v));
            }
        }
        self.emit_domain(Domain::Sound, "SOUNDINFO", event_args);
        if targets.is_empty() {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "SOUNDINFO missing the LET target".to_string(),
            ));
            return Ok(StepOutcome::Continue);
        }
        let Some(mut host) = self.hosts.sound_host.take() else {
            self.report_unimplemented(
                "SOUNDINFO",
                "no SoundHost installed: sound queries cannot read layer state during script execution",
            );
            return Ok(StepOutcome::Continue);
        };
        let result = host.query("SOUNDINFO", &query_args);
        self.hosts.sound_host = Some(host);
        match result {
            Ok(v) => {
                for t in &targets {
                    self.write_target(st, t, &v)?;
                }
            }
            Err(d) => self.report(d),
        }
        Ok(StepOutcome::Continue)
    }
}
