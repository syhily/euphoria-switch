use std::path::Path;
use std::path::PathBuf;

use crate::EXIT_MISSING;
use crate::Failure;
use crate::project::PackSet;
use crate::project::Project;
use crate::project::has_ypf_magic;
use crate::project::is_ypf_name;
use crate::project::looks_like_data_root;
use crate::project::parent_dir;
use crate::project::scan_dirs;

impl Project {
    pub fn discover(root: &Path, data_override: Option<&Path>) -> Result<Self, Failure> {
        let overlay = yu_vfs::SharedMem::new();

        if let Some(data) = data_override {
            if data.is_file() {
                let dir = parent_dir(data);
                return Self::assemble(root, &dir, false, Some(data), overlay);
            }
            if data.is_dir() {
                return Self::assemble(root, data, false, None, overlay);
            }
            return Err(Failure::new(
                EXIT_MISSING,
                format!("the path --data points to does not exist: {}", data.display()),
            ));
        }

        if root.is_file() {
            let dir = parent_dir(root);
            return Self::assemble(&dir, &dir, false, Some(root), overlay);
        }
        if !root.is_dir() {
            return Err(Failure::new(
                EXIT_MISSING,
                format!(
                    "the project root does not exist: {}; expected <project>/data.ypf, <project>/data/ or <project>/pac/*.ypf",
                    root.display()
                ),
            ));
        }

        let dev = root.join("data");
        let data_root = if dev.is_dir() { dev } else { root.to_path_buf() };
        Self::assemble(root, &data_root, true, None, overlay)
    }

    pub(crate) fn assemble(
        root: &Path,
        data_root: &Path,
        scan_project_root: bool,
        preferred: Option<&Path>,
        overlay: yu_vfs::SharedMem,
    ) -> Result<Self, Failure> {
        let mut packs = PackSet::default();
        let mut seen: Vec<PathBuf> = Vec::new();

        let mut roots: Vec<&Path> = vec![data_root];
        if scan_project_root && root != data_root {
            roots.push(root);
        }
        for dir in scan_dirs(&roots) {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_ypf_name(p))
                .collect();

            files.sort();
            for path in files {
                let identity = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if seen.contains(&identity) {
                    continue;
                }
                seen.push(identity);
                if !has_ypf_magic(&path) {
                    packs.skipped.push(path);
                } else {
                    packs.base.push(path);
                }
            }
        }

        packs.base.sort();
        if let Some(preferred) = preferred {
            if !has_ypf_magic(preferred) {
                return Err(Failure::new(
                    EXIT_MISSING,
                    format!(
                        "the given data pack is not a YPF (magic mismatch): {}",
                        preferred.display()
                    ),
                ));
            }
            packs.base = vec![preferred.to_path_buf()];
        }

        let loose = looks_like_data_root(data_root).then(|| data_root.to_path_buf());
        if packs.is_empty() && loose.is_none() {
            return Err(Failure::new(
                EXIT_MISSING,
                format!(
                    "no data entry point: no YPF packs and no loose data directories under {} (ysbin/cg/config/save/pac etc.)",
                    data_root.display()
                ),
            ));
        }
        let resources_dir = data_root.join("resources");
        let resources = resources_dir.is_dir().then_some(resources_dir);

        Ok(Self {
            root: root.to_path_buf(),
            aux_root: if root.is_dir() {
                root.to_path_buf()
            } else {
                data_root.to_path_buf()
            },
            packs,
            loose,
            resources,
            overlay,
            pack_cache: std::sync::Arc::new(std::sync::Mutex::new(None)),
            dir_cache: std::sync::Arc::new(std::sync::Mutex::new(None)),
            mount_cache: std::sync::Arc::new(std::sync::Mutex::new(None)),
        })
    }
}
