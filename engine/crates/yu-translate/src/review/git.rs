use super::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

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

pub fn paths(opt: &Options, base: &str) -> Result<Vec<String>> {
    let mut paths = std::collections::BTreeSet::new();
    let mut commands = vec![
        vec!["diff", "--name-only", "-z", "--no-renames", base, "--"],
        vec!["ls-files", "-z", "--others", "--exclude-standard", "--"],
    ];
    if opt.pr.is_some() || opt.full || opt.paths.iter().any(|p| p == SCENES) {
        commands.push(vec!["ls-files", "-z", "--"]);
    }
    for mut args in commands {
        args.extend(opt.paths.iter().map(String::as_str));
        for file in std::str::from_utf8(&bytes(&opt.root, &args)?)?.split('\0') {
            if opt.pr.is_some() && !proposals::manuscript(file) {
                continue;
            }
            if file.ends_with(".jsonl")
                && !file.ends_with(".human.jsonl")
                && !file.ends_with(".jp.jsonl")
            {
                paths.insert(file.to_owned());
            }
        }
    }
    Ok(paths.into_iter().collect())
}

pub fn snapshot(root: &Path, revision: &str, dirs: &[&str]) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut args = vec!["ls-tree", "-rz", revision, "--"];
    args.extend(dirs);
    let mut names = Vec::new();
    let mut hashes = vec![];
    for line in std::str::from_utf8(&bytes(root, &args)?)?.split('\0') {
        let Some((info, file)) = line.split_once('\t') else {
            continue;
        };
        if !file.ends_with(".jsonl") || file.ends_with(".human.jsonl") {
            continue;
        }
        names.push(file.to_owned());
        writeln!(
            &mut hashes,
            "{}",
            info.split_whitespace().last().context("missing blob")?
        )?;
    }
    blobs(root, revision, names, hashes)
}

pub(crate) fn export_translation(root: &Path, rev: Option<&str>, dest: &Path) -> Result<()> {
    let mut args = match rev {
        None => vec!["ls-files", "--stage", "-z"],
        Some(id) => vec!["ls-tree", "-rz", id],
    };
    args.extend(["--", documents::CONTRACTS, "switch/assets/translate"]);
    let legacy: Vec<_> = documents::legacy_files().collect();
    if let Some(id) = rev {
        if bytes(root, &["ls-tree", id, "--", documents::CONTRACTS])?.is_empty() {
            args.extend(legacy.iter().map(String::as_str));
        }
    }
    let mut names = vec![];
    let mut hashes = vec![];
    for record in std::str::from_utf8(&bytes(root, &args)?)?.split_terminator('\0') {
        let (info, path) = record.split_once('\t').context("invalid Git entry")?;
        if path.starts_with("switch/assets/translate/") && path.ends_with(".md") {
            continue;
        }
        let fields: Vec<_> = info.split_whitespace().collect();
        ensure!(
            matches!(fields.first(), Some(&"100644" | &"100755"))
                && fields.len() == 3
                && path.split('/').all(|p| !matches!(p, "" | ".." | ".")),
            "only regular files are supported: {path}"
        );
        ensure!(rev.is_some() || fields[2] == "0", "unmerged path: {path}");
        names.push(path.to_owned());
        writeln!(hashes, "{}", fields[if rev.is_some() { 2 } else { 1 }])?;
    }
    for (path, data) in blobs(root, rev.unwrap_or("staging area"), names, hashes)? {
        let file = dest.join(path);
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(file, data)?;
    }
    Ok(())
}

fn blobs(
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
    ensure!(
        result.status.success(),
        "cannot read Git snapshot {revision}"
    );
    let mut data = result.stdout.as_slice();
    let mut files = BTreeMap::new();
    for file in names {
        let end = data
            .iter()
            .position(|&c| c == b'\n')
            .context("invalid Git snapshot")?;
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

#[derive(Clone)]
pub struct PullRequest {
    pub info: Value,
    pub url: String,
    pub branch: String,
}

pub(super) fn pr_info(root: &Path, id: &str) -> Result<Value> {
    ensure!(!id.starts_with('-'), "invalid PR");
    let fields="number,title,url,state,baseRefName,baseRefOid,headRefName,headRefOid,headRepository,headRepositoryOwner,isCrossRepository,maintainerCanModify";
    let o = Command::new("gh")
        .current_dir(root)
        .args(["pr", "view", id, "--json", fields])
        .output()
        .context("PR mode requires gh")?;
    ensure!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let info: Value = serde_json::from_slice(&o.stdout)?;
    ensure!(info["state"] == "OPEN", "PR is not open");
    Ok(info)
}

pub fn open_pr(opt: &mut Options, id: &str) -> Result<()> {
    progress::stage(format!("reading PR {id} info"));
    let info = pr_info(&opt.root, id)?;
    let number = info["number"].as_u64().context("invalid PR number")?;
    if id != number.to_string() {
        ensure!(
            pr_info(&opt.root, &number.to_string())?["url"] == info["url"],
            "PR does not match the current repository"
        );
    }
    attach_pr(opt, info)
}

pub(super) fn attach_pr(opt: &mut Options, mut info: Value) -> Result<()> {
    let field = |k: &str| {
        info[k]
            .as_str()
            .with_context(|| format!("missing PR field {k}"))
    };
    let n = info["number"].as_u64().context("invalid PR number")?;
    let head = field("headRefOid")?.to_owned();
    let branch = field("headRefName")?.to_owned();
    text(
        &opt.root,
        &["check-ref-format", &format!("refs/heads/{branch}")],
    )?;
    for (oid, reference) in [
        (
            field("baseRefOid")?,
            format!("refs/heads/{}", field("baseRefName")?),
        ),
        (&head, format!("refs/pull/{n}/head")),
    ] {
        ensure!(
            oid.len() == 40 && oid.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid Git revision"
        );
        if bytes(&opt.root, &["cat-file", "-e", &format!("{oid}^{{commit}}")]).is_err() {
            progress::stage(format!("fetching {reference}"));
            text(
                &opt.root,
                &[
                    "-c",
                    "http.version=HTTP/1.1",
                    "fetch",
                    "--no-tags",
                    "--no-write-fetch-head",
                    "origin",
                    &reference,
                ],
            )?;
            bytes(&opt.root, &["cat-file", "-e", &format!("{oid}^{{commit}}")])
                .context("PR was updated, please retry")?;
        }
    }
    opt.base = text(&opt.root, &["merge-base", field("baseRefOid")?, &head])?;
    let host = field("url")?
        .strip_prefix("https://")
        .and_then(|s| s.split('/').next())
        .context("invalid PR URL")?;
    let repo = if let Some(name) = info["headRepository"]["nameWithOwner"].as_str() {
        name.to_owned()
    } else {
        format!(
            "{}/{}",
            info["headRepositoryOwner"]["login"]
                .as_str()
                .context("missing source account")?,
            info["headRepository"]["name"]
                .as_str()
                .context("missing source repository")?
        )
    };
    let url = format!("https://{host}/{repo}.git");
    info["repository"] = json!(repo);
    let files = bytes(
        &opt.root,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            &opt.base,
            &head,
            "--",
        ],
    )?;
    let mut excluded = vec![];
    let mut manuscripts = vec![];
    for path in String::from_utf8_lossy(&files).split_terminator('\0') {
        if proposals::manuscript(path) {
            manuscripts.push(path.to_owned())
        } else {
            excluded.push(path.to_owned())
        }
    }
    info["target"] = json!(opt.target.name());
    info["excluded"] = json!(excluded);
    info["manuscripts"] = json!(manuscripts);
    opt.pr = Some(PullRequest { info, url, branch });
    Ok(())
}

pub(super) fn live_pr(root: &Path, pr: &PullRequest) -> Result<Value> {
    #[cfg(test)]
    if Path::new(&pr.url).is_dir() {
        let remote = text(
            root,
            &[
                "ls-remote",
                "--",
                &pr.url,
                &format!("refs/heads/{}", pr.branch),
            ],
        )?;
        let mut info = pr.info.clone();
        info["headRefOid"] = json!(remote.split_whitespace().next().context("缺少 PR HEAD")?);
        return Ok(info);
    }
    pr_info(root, pr.info["number"].to_string().as_str())
}

pub(super) fn touched_review(root: &Path, from: &str, to: &str) -> Result<bool> {
    Ok(!bytes(
        root,
        &[
            "diff",
            "--name-only",
            "-z",
            from,
            to,
            "--",
            "switch/assets/translate",
            documents::CONTRACTS,
        ],
    )?
    .is_empty())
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
    pub fn commit(
        self,
        root: &Path,
        expected: &str,
        msg: &str,
        files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<String> {
        ensure!(head(root)? == expected, "HEAD changed");
        self.git(root, &["commit", "-m", msg])?;
        let id = head(root)?;
        let mut args = vec!["restore", "--staged", "--source", &id, "--"];
        args.extend(files.keys().map(String::as_str));
        text(root, &args)
            .with_context(|| format!("commit {id} was created, but staging area update failed"))?;
        Ok(id)
    }
    pub(super) fn write(self, root: &Path, parent: &str, msg: &str) -> Result<String> {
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
        let id = text(
            root,
            &["hash-object", "-w", blob.to_str().context("invalid path")?],
        )?;
        let old = text(root, &["ls-tree", expected, "--", path])?;
        let mode = if old.starts_with("100755") {
            "100755"
        } else {
            "100644"
        };
        staged.git(
            root,
            &["update-index", "--add", "--cacheinfo", mode, &id, path],
        )?;
    }
    staged.git(root, &["diff", "--cached", "--check", expected])?;
    Ok(staged)
}
#[cfg(test)]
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
