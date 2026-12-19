use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::Options;
use crate::review::git::PullRequest;
use crate::review::git::bytes;
use crate::review::git::text;
use crate::review::progress;
use crate::review::proposals;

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
