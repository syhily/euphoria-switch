use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;

pub fn bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git").current_dir(root).args(args).output()?;
    ensure!(
        output.status.success(),
        "git {}: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

pub fn text(root: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(bytes(root, args)?)?.trim_end().to_owned())
}

pub fn head(root: &Path) -> Result<String> {
    text(root, &["rev-parse", "HEAD"])
}

pub(super) fn blobs(
    root: &Path,
    revision: &str,
    names: Vec<String>,
    hashes: Vec<u8>,
) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut input = tempfile::tempfile()?;
    input.write_all(&hashes)?;
    std::io::Seek::rewind(&mut input)?;
    let result = Command::new("git")
        .current_dir(root)
        .args(["cat-file", "--batch"])
        .stdin(input)
        .output()?;
    ensure!(result.status.success(), "cannot read Git snapshot {revision}");
    let mut data = result.stdout.as_slice();
    let mut files = BTreeMap::new();
    for file in names {
        let end = data.iter().position(|&c| c == b'\n').context("invalid Git snapshot")?;
        let size = std::str::from_utf8(&data[..end])?
            .split_whitespace()
            .last()
            .context("missing blob size")?
            .parse::<usize>()?;
        data = &data[end + 1..];
        ensure!(size < data.len(), "snapshot truncated: {file}");
        files.insert(file, data[..size].to_vec());
        data = &data[size + 1..];
    }
    Ok(files)
}

pub struct Staged {
    tmp: tempfile::TempDir,
    index: PathBuf,
}

impl Staged {
    fn git(&self, root: &Path, args: &[&str]) -> Result<()> {
        let output = Command::new("git")
            .current_dir(root)
            .env("GIT_INDEX_FILE", &self.index)
            .args(args)
            .output()?;
        ensure!(
            output.status.success(),
            "git {}: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(())
    }

    pub fn commit(self, root: &Path, expected: &str, msg: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<String> {
        ensure!(head(root)? == expected, "HEAD changed");
        self.git(root, &["commit", "-m", msg])?;
        let id = head(root)?;
        let mut args = vec!["restore", "--staged", "--source", &id, "--"];
        args.extend(files.keys().map(String::as_str));
        text(root, &args).with_context(|| format!("commit {id} was created, but staging area update failed"))?;
        Ok(id)
    }

    pub(in crate::review) fn write(self, root: &Path, parent: &str, msg: &str) -> Result<String> {
        let output = Command::new("git")
            .current_dir(root)
            .env("GIT_INDEX_FILE", &self.index)
            .arg("write-tree")
            .output()?;
        ensure!(output.status.success(), "cannot generate PR commit tree");
        let tree = String::from_utf8(output.stdout)?;
        text(root, &["commit-tree", tree.trim(), "-p", parent, "-m", msg])
    }
}

pub fn stage(root: &Path, expected: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<Staged> {
    let tmp = tempfile::tempdir()?;
    let staged = Staged {
        index: tmp.path().join("index"),
        tmp,
    };
    staged.git(root, &["read-tree", expected])?;
    for (i, (path, data)) in files.iter().enumerate() {
        let blob = staged.tmp.path().join(i.to_string());
        std::fs::write(&blob, data)?;
        let id = text(root, &["hash-object", "-w", blob.to_str().context("invalid path")?])?;
        let old = text(root, &["ls-tree", expected, "--", path])?;
        let mode = if old.starts_with("100755") { "100755" } else { "100644" };
        staged.git(root, &["update-index", "--add", "--cacheinfo", mode, &id, path])?;
    }
    staged.git(root, &["diff", "--cached", "--check", expected])?;
    Ok(staged)
}

pub fn commit(
    root: &Path,
    expected: &str,
    msg: &str,
    files: &BTreeMap<String, Vec<u8>>,
    detached: bool,
) -> Result<String> {
    let staged = stage(root, expected, files)?;
    if detached {
        staged.write(root, expected, msg)
    } else {
        staged.commit(root, expected, msg, files)
    }
}
