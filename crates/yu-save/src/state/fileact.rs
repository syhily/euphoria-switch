use yu_model::event::Domain;

mod delete;

use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

use crate::error;
use crate::error::code;
use crate::state::SaveState;
use crate::state::decode_name;

impl SaveState {
    pub fn apply_event(&mut self, ev: &VmEvent, yscm: &YscmTable) {
        let VmEvent::DomainCall {
            frame,
            domain: Domain::Save | Domain::File,
            name,
            ..
        } = ev
        else {
            return;
        };
        let args: Vec<(String, &Value)> = ev
            .domain_args(yscm)
            .map(|list| list.into_iter().map(|a| (a.name.into_owned(), a.value)).collect())
            .unwrap_or_default();
        let command = name.as_str();
        match command {
            "SAVE" | "LOAD" | "SAVEEND" => {}
            "FILEACT" => {
                self.fileact_calls += 1;
                self.apply_fileact(*frame, &args);
            }
            "SAVEINFO" => {}
            "FILEINFO" => {}
            other => {
                self.push_diag(error::at_command(
                    error::unimplemented(
                        code::COMMAND_UNIMPLEMENTED,
                        format!("save/file domain command {other} is not wired"),
                    ),
                    *frame,
                    other,
                ));
            }
        }
    }

    pub fn apply_fileact(&mut self, frame: u64, args: &[(String, &Value)]) {
        let mut file: Option<String> = None;
        let mut file2: Option<String> = None;
        let mut folder: Option<String> = None;
        let mut copy = false;
        let mut delete = false;
        let mut exec = false;
        let mut layer_export = false;
        for (name, value) in args {
            let flag = |v: &Value| v.as_int().map(|n| n != 0).unwrap_or(false);
            match name.as_str() {
                "FILE" => {
                    if let Value::Str(bytes) = value {
                        file = Some(decode_name(bytes));
                    }
                }
                "FILE2" => {
                    if let Value::Str(bytes) = value {
                        file2 = Some(decode_name(bytes));
                    }
                }
                "FOLDER" => {
                    if let Value::Str(bytes) = value {
                        folder = Some(decode_name(bytes));
                    }
                }
                "COPY" => copy = flag(value),
                "DELETE" => delete = flag(value),
                "EXEC" => {
                    exec = flag(value);
                }
                "ID" | "BMP" | "PNG" | "JPG" => layer_export = layer_export || flag(value),
                "PARAM" | "SET" => {}
                _ => {}
            }
        }
        if layer_export {
            self.push_diag(error::at_command(
                error::unimplemented(
                    code::COMMAND_UNIMPLEMENTED,
                    "FILEACT layer export (ID/BMP/PNG/JPG) is not implemented (needs a gfx layer pixel export surface)"
                        .to_string(),
                ),
                frame,
                "FILEACT",
            ));
        }
        if exec {
            self.push_diag(error::at_command(
                error::info(
                    code::EXEC_REFUSED,
                    "FILEACT[EXEC] host security policy rejects external programs (official launches a subprocess; this kernel does not run EXEs)".to_string(),
                ),
                frame,
                "FILEACT",
            ));
        }
        if copy {
            self.fileact_copy(frame, file.as_deref(), file2.as_deref());
        }
        if delete {
            if let Some(folder) = folder.filter(|_| file.is_none()) {
                self.fileact_delete_dir(frame, &folder);
            } else {
                self.fileact_delete_file(frame, file.as_deref());
            }
        }
    }

    pub(crate) fn fileact_copy(&mut self, frame: u64, file: Option<&str>, file2: Option<&str>) {
        let (Some(from), Some(to)) = (file, file2) else {
            self.push_diag(error::at_command(
                error::recoverable(code::ARG_MISSING, "FILEACT[COPY] needs FILE and FILE2"),
                frame,
                "FILEACT",
            ));
            return;
        };
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[COPY {from} -> {to}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let (src, dst) = match (self.confined_path(from), self.confined_path(to)) {
            (Ok(s), Ok(d)) => (s, d),
            (Err(d), _) | (_, Err(d)) => {
                self.push_diag(error::at_command(d, frame, "FILEACT"));
                return;
            }
        };
        match self.fs.copy(&src, &dst) {
            Ok(n) => {
                self.refresh_slots();
                self.push_diag(error::at_command(
                    error::info(
                        code::COMMAND_UNIMPLEMENTED,
                        format!("FILEACT[COPY] {from} -> {to}({n}B)"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_MISSING,
                        format!("FILEACT[COPY] source does not exist: {from}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(code::FILE_WRITE, format!("FILEACT[COPY] failed: {from} -> {to}: {e}")),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }
}
