use std::path::Path;
use std::process::Command;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::Options;
use crate::review::git::core::bytes;
use crate::review::git::core::text;
use crate::review::progress;
use crate::review::proposals;

#[derive(Clone)]
pub struct PullRequest {
    pub info: Value,
    pub url: String,
    pub branch: String,
}

pub(super) fn pr_info(root: &Path, id: &str) -> Result<Value> {
    ensure!(!id.starts_with('-'), "invalid PR");
    let fields = "number,title,url,state,baseRefName,baseRefOid,headRefName,headRefOid,headRepository,headRepositoryOwner,isCrossRepository,maintainerCanModify";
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

pub(in crate::review) fn live_pr(root: &Path, pr: &PullRequest) -> Result<Value> {
    if Path::new(&pr.url).is_dir() {
        let remote = text(
            root,
            &["ls-remote", "--", &pr.url, &format!("refs/heads/{}", pr.branch)],
        )?;
        let mut info = pr.info.clone();
        info["headRefOid"] = json!(remote.split_whitespace().next().context("缺少 PR HEAD")?);
        return Ok(info);
    }
    pr_info(root, pr.info["number"].to_string().as_str())
}

pub(crate) fn attach_pr(opt: &mut Options, mut info: Value) -> Result<()> {
    let field = |k: &str| info[k].as_str().with_context(|| format!("missing PR field {k}"));
    let n = info["number"].as_u64().context("invalid PR number")?;
    let head = field("headRefOid")?.to_owned();
    let branch = field("headRefName")?.to_owned();
    text(&opt.root, &["check-ref-format", &format!("refs/heads/{branch}")])?;
    for (oid, reference) in [
        (field("baseRefOid")?, format!("refs/heads/{}", field("baseRefName")?)),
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
        &["diff", "--no-renames", "--name-only", "-z", &opt.base, &head, "--"],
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
