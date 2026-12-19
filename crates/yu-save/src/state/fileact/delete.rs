use std::path::Path;
use std::path::PathBuf;

use yu_diag::Diag;

use crate::error;
use crate::error::code;
use crate::state::SaveState;
use crate::state::has_absolute_root;
use crate::state::script_visible_root;

impl SaveState {
    pub(crate) fn fileact_delete_file(&mut self, frame: u64, file: Option<&str>) {
        let Some(file) = file else {
            self.push_diag(error::at_command(
                error::recoverable(code::ARG_MISSING, "FILEACT[DELETE] missing FILE"),
                frame,
                "FILEACT",
            ));
            return;
        };
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[DELETE {file}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let path = match self.confined_path(file) {
            Ok(path) => path,
            Err(diag) => {
                self.push_diag(error::at_command(diag, frame, "FILEACT"));
                return;
            }
        };
        match self.fs.remove_file(&path) {
            Ok(()) => {
                self.refresh_slots();
                self.push_diag(error::at_command(
                    error::info(code::FILE_DELETED, format!("FILEACT[DELETE] deleted {file}")),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::verbose(
                        code::FILE_MISSING,
                        format!("FILEACT[DELETE] target does not exist (idempotent): {file}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(code::FILE_WRITE, format!("FILEACT[DELETE] failed: {file}: {e}")),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }

    pub(crate) fn fileact_delete_dir(&mut self, frame: u64, folder: &str) {
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[DELETE FOLDER {folder}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let path = match self.confined_path(folder) {
            Ok(path) => path,
            Err(diag) => {
                self.push_diag(error::at_command(diag, frame, "FILEACT"));
                return;
            }
        };

        match self.fs.remove_dir(&path) {
            Ok(()) => {
                self.push_diag(error::at_command(
                    error::info(
                        code::FILE_DELETED,
                        format!("FILEACT[DELETE] removed the empty folder {folder}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_MISSING,
                        format!("FILEACT[DELETE] folder does not exist: {folder}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_WRITE,
                        format!("FILEACT[DELETE] folder failed (empty folders only): {folder}: {e}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }

    pub fn confined_path(&self, name: &str) -> Result<PathBuf, Diag> {
        if name.is_empty() {
            return Err(error::recoverable(code::ARG_MISSING, "path name is empty"));
        }
        let raw = Path::new(name);

        if has_absolute_root(raw) {
            for comp in raw.components() {
                if matches!(comp, std::path::Component::ParentDir) {
                    return Err(error::recoverable(
                        code::PATH_ESCAPE,
                        format!("path contains `..`: {name}"),
                    ));
                }
            }

            let visible_root = script_visible_root(&self.root);
            let (target, lexical_ok) = if raw == visible_root.as_path() || raw.starts_with(&visible_root) {
                let rel = raw.strip_prefix(&visible_root).unwrap_or_else(|_| Path::new(""));
                let target = self.root.join(rel);
                let ok = target == self.root || target.starts_with(&self.root);
                (target, ok)
            } else {
                let ok = raw == self.root.as_path() || raw.starts_with(&self.root);
                (raw.to_path_buf(), ok)
            };

            let (Some(root), Some(resolved)) = (self.fs.canonicalize(&self.root), self.fs.canonicalize(&target)) else {
                return if lexical_ok {
                    Ok(target)
                } else {
                    Err(error::recoverable(
                        code::PATH_ESCAPE,
                        format!("absolute path outside the save root: {name}"),
                    ))
                };
            };
            return if resolved.starts_with(&root) {
                Ok(resolved)
            } else {
                Err(error::recoverable(
                    code::PATH_ESCAPE,
                    format!("target escapes the save root after resolution: {name}"),
                ))
            };
        }

        let mut normalized = name.replace('\\', "/");

        while normalized.contains("//") {
            normalized = normalized.replace("//", "/");
        }
        let normalized = normalized.strip_prefix("./").unwrap_or(&normalized);
        let rel = normalized.strip_prefix("save/").unwrap_or(normalized);
        if rel.is_empty() {
            return Err(error::recoverable(code::ARG_MISSING, "path name is empty"));
        }
        if rel.split('/').any(|c| c == "..") {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("path contains `..`: {name}"),
            ));
        }

        if rel.starts_with('/') || (cfg!(windows) && rel.contains(':')) {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("path is absolute or drive-prefixed; rejected: {name}"),
            ));
        }
        let joined = self.root.join(rel);
        let Some(resolved) = self.fs.canonicalize(&joined) else {
            return Ok(joined);
        };
        let Some(root) = self.fs.canonicalize(&self.root) else {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                "save root does not exist (cannot check boundaries)",
            ));
        };
        if resolved.starts_with(&root) {
            Ok(resolved)
        } else {
            Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("target escapes the save root after resolution: {name}"),
            ))
        }
    }
}
