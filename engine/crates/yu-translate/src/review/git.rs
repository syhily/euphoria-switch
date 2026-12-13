use super::*;
use std::io::Write;
use std::path::Path;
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
    if opt.full || opt.paths.iter().any(|p| p == SCENES) {
        commands.push(vec!["ls-files", "-z", "--"]);
    }
    for mut args in commands {
        args.extend(opt.paths.iter().map(String::as_str));
        for file in std::str::from_utf8(&bytes(&opt.root, &args)?)?.split('\0') {
            if file.ends_with(".jsonl") && !file.ends_with(".human.jsonl") && !file.ends_with(".jp.jsonl") {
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
        writeln!(&mut hashes, "{}", info.split_whitespace().last().context("缺少 blob")?)?;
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
        let (info, path) = record.split_once('\t').context("无效 Git 条目")?;
        if path.starts_with("switch/assets/translate/") && path.ends_with(".md") {
            continue;
        }
        let fields: Vec<_> = info.split_whitespace().collect();
        ensure!(
            matches!(fields.first(), Some(&"100644" | &"100755"))
                && fields.len() == 3
                && path.split('/').all(|p| !matches!(p, "" | ".." | ".")),
            "仅支持普通文件：{path}"
        );
        ensure!(rev.is_some() || fields[2] == "0", "尚未合并：{path}");
        names.push(path.to_owned());
        writeln!(hashes, "{}", fields[if rev.is_some() { 2 } else { 1 }])?;
    }
    for (path, data) in blobs(root, rev.unwrap_or("暂存区"), names, hashes)? {
        let file = dest.join(path);
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(file, data)?;
    }
    Ok(())
}

fn blobs(root: &Path, revision: &str, names: Vec<String>, hashes: Vec<u8>) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut input = tempfile::tempfile()?;
    input.write_all(&hashes)?;
    std::io::Seek::rewind(&mut input)?;
    let result = Command::new("git")
        .current_dir(root)
        .args(["cat-file", "--batch"])
        .stdin(input)
        .output()?;
    ensure!(result.status.success(), "无法读取 Git 快照 {revision}");
    let mut data = result.stdout.as_slice();
    let mut files = BTreeMap::new();
    for file in names {
        let end = data.iter().position(|&c| c == b'\n').context("无效的 Git 快照")?;
        let size = std::str::from_utf8(&data[..end])?
            .split_whitespace()
            .last()
            .context("blob 大小缺失")?
            .parse::<usize>()?;
        data = &data[end + 1..];
        ensure!(size < data.len(), "快照截断: {file}");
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

pub fn open_pr(opt: &mut Options, id: &str) -> Result<()> {
    ensure!(!id.starts_with('-'), "无效 PR");
    let fields="number,title,url,state,baseRefName,baseRefOid,headRefName,headRefOid,headRepository,headRepositoryOwner,isCrossRepository";
    let o = Command::new("gh")
        .current_dir(&opt.root)
        .args(["pr", "view", id, "--json", fields])
        .output()
        .context("PR 模式需要 gh")?;
    ensure!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut info: Value = serde_json::from_slice(&o.stdout)?;
    ensure!(info["state"] == "OPEN", "PR 未开放");
    let field = |k: &str| info[k].as_str().with_context(|| format!("缺少 PR 字段 {k}"));
    let n = info["number"].as_u64().context("无效 PR 编号")?;
    let head = field("headRefOid")?.to_owned();
    let branch = field("headRefName")?.to_owned();
    text(&opt.root, &["check-ref-format", &format!("refs/heads/{branch}")])?;
    text(&opt.root, &["fetch", "origin", field("baseRefName")?])?;
    text(&opt.root, &["fetch", "origin", &format!("pull/{n}/head")])?;
    ensure!(text(&opt.root, &["rev-parse", "FETCH_HEAD"])? == head, "PR 已更新");
    opt.base = text(&opt.root, &["merge-base", field("baseRefOid")?, &head])?;
    let host = field("url")?
        .strip_prefix("https://")
        .and_then(|s| s.split('/').next())
        .context("无效 PR URL")?;
    let repo = if let Some(name) = info["headRepository"]["nameWithOwner"].as_str() {
        name.to_owned()
    } else {
        format!(
            "{}/{}",
            info["headRepositoryOwner"]["login"].as_str().context("缺少来源账户")?,
            info["headRepository"]["name"].as_str().context("缺少来源库")?
        )
    };
    let url = format!("https://{host}/{repo}.git");
    info["repository"] = json!(repo);
    let worktree = opt
        .project
        .join(format!("target/review/git-review-worktrees/pr-{n}-{}", super::token()?));
    std::fs::create_dir_all(worktree.parent().unwrap())?;
    text(
        &opt.root,
        &[
            "worktree",
            "add",
            "--detach",
            worktree.to_str().context("无效路径")?,
            &head,
        ],
    )?;
    opt.root = worktree;
    opt.pr = Some(PullRequest { info, url, branch });
    Ok(())
}

// Build the commit from HEAD and selected blobs, never staging the user's working files.
pub fn commit(root: &Path, expected: &str, msg: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<String> {
    let tmp = tempfile::tempdir()?;
    let index = tmp.path().join("index");
    let staged = |args: &[&str]| -> Result<()> {
        let output = Command::new("git")
            .current_dir(root)
            .env("GIT_INDEX_FILE", &index)
            .args(args)
            .output()?;
        ensure!(
            output.status.success(),
            "git {}: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(())
    };
    staged(&["read-tree", expected])?;
    for (i, (path, data)) in files.iter().enumerate() {
        let blob = tmp.path().join(i.to_string());
        std::fs::write(&blob, data)?;
        let id = text(root, &["hash-object", "-w", blob.to_str().context("无效路径")?])?;
        let old = text(root, &["ls-tree", expected, "--", path])?;
        let mode = if old.starts_with("100755") { "100755" } else { "100644" };
        staged(&["update-index", "--add", "--cacheinfo", mode, &id, path])?;
    }
    staged(&["diff", "--cached", "--check", expected])?;
    ensure!(head(root)? == expected, "HEAD 已变动");
    staged(&["commit", "-m", msg])?;
    let id = head(root)?;
    let mut args = vec!["restore", "--staged", "--source", &id, "--"];
    args.extend(files.keys().map(String::as_str));
    text(root, &args).with_context(|| format!("提交 {id} 已创建，暂存区更新失败"))?;
    Ok(id)
}
