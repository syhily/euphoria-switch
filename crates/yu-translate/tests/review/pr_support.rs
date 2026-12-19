use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde_json::json;
use yu_translate::review::Options;
use yu_translate::review::git;

use crate::FILE;
use crate::Fixture;
use crate::rows;

pub(crate) fn pr_fixture(f: &Fixture, remote: &Path) -> Result<Options> {
    let mut opt = f.opt.clone();
    opt.base = git::head(f.root())?;
    let files = BTreeMap::from([
        (FILE.to_string(), rows(&[(1, "远甲"), (2, "远乙"), (3, "未变更")])),
        ("unrelated".into(), b"foreign".to_vec()),
        ("docs/translate/contracts/glossary.md".into(), b"invalid".to_vec()),
    ]);
    let oid = git::commit(f.root(), &opt.base, "remote", &files, true)?;
    git::text(
        f.root(),
        &["push", remote.to_str().unwrap(), &format!("{oid}:refs/heads/review")],
    )?;
    opt.pr = Some(git::PullRequest {
        info: json!({"number":1,"url":"https://example.org/owner/repo/pull/1","headRefOid":oid,"baseRefName":"main","headRefName":"review","repository":"fork/repo","target":"local"}),
        url: remote.to_string_lossy().into_owned(),
        branch: "review".into(),
    });
    Ok(opt)
}
