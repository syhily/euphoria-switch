use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::AUX;
use crate::review::Options;
use crate::review::SCENES;
use crate::review::corpus;
use crate::review::field;
use crate::review::git;
use crate::review::key;
use crate::review::model::Scene;
use crate::review::model::translation;
use crate::review::parse_rows;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Local,
    Source,
    Feedback,
    Sync,
}
impl Target {
    pub fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Source => "source",
            Self::Feedback => "feedback",
            Self::Sync => "sync",
        }
    }
    pub fn from_payload(p: &Value, default: Self) -> Result<Self> {
        match p["target"].as_str() {
            None => Ok(default),
            Some("local") => Ok(Self::Local),
            Some("source") => Ok(Self::Source),
            Some("sync") => Ok(Self::Sync),
            Some("feedback") => Ok(Self::Feedback),
            Some(_) => bail!("unknown commit target"),
        }
    }

    pub(super) fn session(self) -> &'static str {
        match self {
            Self::Sync => "local",
            other => other.name(),
        }
    }
}

pub fn manuscript(path: &str) -> bool {
    AUX.contains(&path)
        || path
            .strip_prefix(SCENES)
            .and_then(|s| s.strip_prefix('/'))
            .and_then(|s| s.strip_prefix('s'))
            .and_then(|s| s.strip_suffix(".jsonl"))
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

pub struct Offer {
    pub row: Value,
    pub detail: Value,
    pub blocked: bool,
}

pub fn compare(
    scene: &Scene,
    ancestor: &[Value],
    remote: &[Value],
    base_jp: &BTreeMap<String, String>,
    pr_jp: &BTreeMap<String, String>,
    skipped: &mut Vec<String>,
) -> BTreeMap<String, Offer> {
    let before: BTreeMap<_, _> = ancestor.iter().map(|r| (key(r), r)).collect();
    let after: BTreeMap<_, _> = remote.iter().map(|r| (key(r), r)).collect();
    let mut offers = BTreeMap::new();
    for k in before.keys().chain(after.keys()).copied().collect::<BTreeSet<_>>() {
        let a = before.get(k).copied();
        let b = after.get(k).copied();
        let old = a.and_then(translation);
        let new = b.and_then(translation);
        let source_changed = base_jp.get(k) != pr_jp.get(k);
        if old == new && !source_changed {
            continue;
        }
        let Some(local) = scene.pairs.get(k).and_then(|p| p.1).map(|i| &scene.work[i]) else {
            skipped.push(format!("{k} · no corresponding local manuscript entry"));
            continue;
        };
        let current = translation(local);
        let status = if a.is_none() || new.is_none() {
            "结构变化"
        } else if source_changed || pr_jp.get(k).is_none() || scene.jp.get(k) != pr_jp.get(k) {
            "原文变化"
        } else if ["script_id", "pc", "line", "source", "unit"]
            .iter()
            .any(|&col| b.is_some_and(|v| v[col] != local[col]) || a.is_some_and(|v| v[col] != local[col]))
        {
            "结构变化"
        } else if new == current {
            "已一致"
        } else if current != old {
            "双方修改"
        } else {
            "PR 修改"
        };
        let mut row = local.clone();
        row["translation"] = json!(new);
        let blocked = matches!(status, "原文变化" | "结构变化");
        let detail =
            json!({"status":status,"ancestor":old,"blocked":blocked,"source":if blocked {pr_jp.get(k)}else{None}});
        offers.insert(k.into(), Offer { row, detail, blocked });
    }
    offers
}

pub fn reference_name(path: &str, suffix: &str) -> String {
    format!("{}{suffix}", path.strip_suffix(".jsonl").unwrap_or(path))
}

pub fn japanese(
    snapshot: &corpus::Snapshot,
    name: &str,
    field_name: &str,
    work: Option<&[u8]>,
    parsed: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let bytes: &[u8] = snapshot.get(name).map_or(&[], Vec::as_slice);
    if bytes == work.unwrap_or_default() {
        return Ok(parsed.clone());
    }
    Ok(field(parse_rows(bytes, name)?, field_name))
}

pub fn current(root: &Path, pr: &git::PullRequest) -> Result<()> {
    let live = git::live_pr(root, pr)?;
    ensure!(
        ["headRefOid", "baseRefName", "headRefName", "url"]
            .iter()
            .all(|&field| live[field] == pr.info[field]),
        "PR was updated; refresh the page; only changed entries need review"
    );
    Ok(())
}

pub fn refresh(opt: &mut Options) -> Result<()> {
    let pr = opt.pr.clone().context("PR required")?;
    if Path::new(&pr.url).is_dir() {
        let info = git::live_pr(&opt.root, &pr)?;
        let oid = info["headRefOid"].as_str().context("缺少 PR HEAD")?;
        if git::bytes(&opt.root, &["cat-file", "-e", &format!("{oid}^{{commit}}")]).is_err() {
            git::text(
                &opt.root,
                &[
                    "fetch",
                    "--no-tags",
                    "--no-write-fetch-head",
                    &pr.url,
                    &format!("refs/heads/{}", pr.branch),
                ],
            )?;
        }
        let mut updated = pr;
        updated.info["headRefOid"] = json!(oid);
        opt.pr = Some(updated);
        return Ok(());
    }
    let info = git::live_pr(&opt.root, &pr)
        .context("PR was updated, failed to read latest version; reopen the review page")?;
    git::attach_pr(opt, info).context("PR was updated, failed to load latest version; reopen the review page")
}

pub fn feedback(root: &Path, pr: &git::PullRequest, p: &Value) -> Result<Value> {
    let body = p["body"].as_str().context("missing review comment")?.trim();
    ensure!(
        !body.is_empty() && body.chars().count() <= 60000,
        "review comment is empty or too long"
    );
    let event = p["event"].as_str().context("missing review verdict")?;
    ensure!(
        matches!(event, "COMMENT" | "APPROVE" | "REQUEST_CHANGES"),
        "unknown review verdict"
    );
    current(root, pr)?;
    let mut cmd = std::process::Command::new("gh");
    let route = format!("repos/{{owner}}/{{repo}}/pulls/{}/reviews", pr.info["number"]);
    let payload = json!({"commit_id":pr.info["headRefOid"],"event":event,"body":body});
    let mut child = cmd
        .current_dir(root)
        .args(["api", "--method", "POST", &route, "--input", "-", "--jq", ".html_url"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    serde_json::to_writer(child.stdin.take().context("cannot send feedback")?, &payload)?;
    let result = child.wait_with_output()?;
    ensure!(
        result.status.success(),
        "GitHub Review：{}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(json!({"url":String::from_utf8(result.stdout)?.trim()}))
}
