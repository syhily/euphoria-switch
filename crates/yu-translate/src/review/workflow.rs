mod build;
mod commit;
mod preview;
mod view;

use std::collections::BTreeMap;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Result;
use anyhow::ensure;

use crate::review::Options;
use crate::review::documents;
use crate::review::git;
use crate::review::model::Scene;
use crate::review::storage::Store;

pub struct Review {
    pub opt: Options,
    pub page: Vec<u8>,
    pub id: String,
    pub head: String,
    pub base: String,
    pub scenes: BTreeMap<String, Scene>,
    pub docs: documents::Index,
    pub store: Store,
}

fn safe_path(root: &Path, path: &str) -> Result<PathBuf> {
    let mut p = root.to_owned();
    for c in Path::new(path).components() {
        ensure!(matches!(c, Component::Normal(_)), "path escapes repository");
        p.push(c);
        ensure!(!p.is_symlink(), "writing through symlink is not allowed: {path}");
    }
    Ok(p)
}

fn docs_translate_changes(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut paths = std::collections::BTreeSet::new();
    for args in [
        vec!["diff", "--name-only", "-z", "HEAD", "--", "docs/translate"],
        vec![
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            "docs/translate",
        ],
    ] {
        for path in String::from_utf8(git::bytes(root, &args)?)?
            .split_terminator('\0')
            .filter(|path| !path.is_empty())
        {
            paths.insert(path.to_owned());
        }
    }
    let mut files = BTreeMap::new();
    for path in paths {
        let file = safe_path(root, &path)?;
        if file.is_file() {
            files.insert(path, std::fs::read(file)?);
        }
    }
    Ok(files)
}

struct Update {
    id: String,
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}
