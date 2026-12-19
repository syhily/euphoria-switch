use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::json;
use yu_translate::review::proposals::Target;
use yu_translate::review::workflow::Review;

use super::*;

#[test]
fn guides_do_not_participate_in_contracts_or_review_progress() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join(yu_translate::review::documents::CONTRACTS);
    fs::create_dir_all(&dir)?;
    for entry in fs::read_dir(root.join(yu_translate::review::documents::CONTRACTS))? {
        let entry = entry?;
        if entry.path().extension().is_some_and(|ext| ext == "md") {
            fs::copy(entry.path(), dir.join(entry.file_name()))?;
        }
    }
    let initial = load_index(temp.path())?;
    let data = initial.metadata();
    assert_eq!(data["passes"].as_array().unwrap().len(), 4);
    for id in [
        "pass:compare",
        "pass:cold",
        "pass:read",
        "pass:h",
        "binding:choices",
        "binding:names",
    ] {
        assert_eq!(data["documents"][id]["path"], "docs/translate/contracts/checks.md");
    }
    for name in ["README.md", "translation-style.md", "style-guide.md", "notes.md"] {
        fs::write(
            temp.path().join("docs/translate").join(name),
            "<!-- yu:table bad -->\n| stub |\ns99999:pc99",
        )?;
    }
    initial.verify_files(temp.path())?;
    let edited = load_index(temp.path())?;
    assert_eq!(initial.baseline(), edited.baseline());
    assert_eq!(data, edited.metadata());
    let checks = dir.join("checks.md");
    fs::write(&checks, fs::read_to_string(&checks)?.replace("| compare |", "| cold |"))?;
    assert!(initial.verify_files(temp.path()).is_err());
    assert!(load_index(temp.path()).is_err());
    Ok(())
}

pub(super) fn pr_fixture(f: &Fixture, remote: &Path) -> Result<Options> {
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

#[test]
fn pr_local_preserves_dirty_rows_and_uses_local_contracts() -> Result<()> {
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let opt = pr_fixture(&f, bare.path())?;
    let before = rows(&[(1, "审定译法"), (2, "本地保留"), (3, "本地独有")]);
    fs::write(f.root().join(FILE), &before)?;
    let mut r = Review::build(opt.clone(), None)?;
    let page = public(&r);
    let entry = &page["scenes"][0]["entries"][0];
    assert_eq!(entry["proposal"]["status"], "双方修改");
    assert_eq!(entry["proposal"]["ancestor"], "原甲");
    assert_eq!(entry["before"], "审定译法");
    assert_eq!(entry["after"], "远甲");
    assert_eq!(entry["human"], "旧人工");
    assert_eq!(entry["japanese"], "解錠者");
    assert_eq!(page["scenes"][0]["entries"][2]["changed"], false);
    assert!(pick(&mut r, json!({"word:s1:pc3":"new"})).is_err());
    assert!(
        pick(
            &mut r,
            json!({"word:s1:pc1":{"kind":"custom","base":"new","text":"かな"}})
        )
        .is_err()
    );
    let selected = json!({"word:s1:pc1":"new","word:s1:pc2":"old"});
    pick(&mut r, selected.clone())?;
    assert_eq!(f.file(), rows(&[(1, "远甲"), (2, "本地保留"), (3, "本地独有")]));
    pick(&mut r, json!({}))?;
    assert_eq!(f.file(), before);
    let payload = json!({"message":"pick","choices":{"s1":selected}});
    let preview = request(&mut r, "preview", payload.clone())?;
    assert_eq!(preview["scenes"]["s1"][1][1], "原乙");
    request(&mut r, "commit", payload)?;
    assert_eq!(
        git::bytes(f.root(), &["show", &format!("HEAD:{FILE}")])?,
        rows(&[(1, "远甲"), (2, "原乙"), (3, "未变更")])
    );
    assert_eq!(f.file(), rows(&[(1, "远甲"), (2, "本地保留"), (3, "本地独有")]));
    assert!(!f.root().join("unrelated").exists());
    assert_eq!(
        git::text(bare.path(), &["rev-parse", "review"])?,
        opt.pr.unwrap().info["headRefOid"]
    );
    Ok(())
}

#[test]
fn pr_review_commits_accepted_changes_to_main_and_discards_to_pr() -> Result<()> {
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let opt = pr_fixture(&f, bare.path())?;
    let original_pr = opt.pr.as_ref().unwrap().info["headRefOid"].as_str().unwrap().to_owned();
    fs::write(
        f.root().join(FILE),
        rows(&[(1, "审定译法"), (2, "本地保留"), (3, "本地独有")]),
    )?;
    let mut r = Review::build(opt, None)?;
    let selected = json!({"s1":{"word:s1:pc1":"new","word:s1:pc2":"old"}});

    let main = request(
        &mut r,
        "commit",
        json!({"message":"accept reviewed translations","choices":selected.clone(),"target":"local"}),
    )?;
    assert_eq!(main["target"], "local");
    assert_eq!(git::head(f.root())?, main["commit"].as_str().unwrap());
    assert_eq!(
        git::bytes(f.root(), &["show", &format!("main:{FILE}")])?,
        rows(&[(1, "远甲"), (2, "原乙"), (3, "未变更")])
    );
    assert_eq!(git::text(bare.path(), &["rev-parse", "review"])?, original_pr);

    let preview = request(&mut r, "preview", json!({"choices":selected.clone(),"target":"source"}))?;
    assert_eq!(preview["scenes"]["s1"][0][1], "远甲");
    assert_eq!(preview["scenes"]["s1"][1][1], "本地保留");
    let discarded = request(
        &mut r,
        "commit",
        json!({"message":"discard rejected translations","choices":selected,"target":"source"}),
    )?;
    assert_eq!(discarded["target"], "source");
    assert_eq!(public(&r)["lastCommit"]["target"], "source");
    assert_eq!(git::head(f.root())?, main["commit"].as_str().unwrap());
    assert_eq!(
        git::bytes(bare.path(), &["show", &format!("review:{FILE}")])?,
        rows(&[(1, "远甲"), (2, "本地保留"), (3, "未变更")])
    );
    Ok(())
}

#[test]
fn pr_session_scope_and_head_refresh() -> Result<()> {
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let mut opt = pr_fixture(&f, bare.path())?;
    fs::write(f.root().join(FILE), rows(&[(1, "远甲"), (2, "原乙"), (3, "未变更")]))?;
    let mut r = Review::build(opt.clone(), None)?;
    assert_eq!(public(&r)["pr"]["counts"]["已一致"], 1);
    request(
        &mut r,
        "session",
        json!({"state":{"choices":{"s1":{"word:s1:pc1":"old","word:s1:pc2":"new"}}},"preferences":{}}),
    )?;
    let mut other = opt.clone();
    other.pr.as_mut().unwrap().info["number"] = json!(2);
    assert!(public(&Review::build(other, None)?)["resume"]["choices"].is_null());
    let pr = opt.pr.as_mut().unwrap();
    let oid = git::commit(
        f.root(),
        pr.info["headRefOid"].as_str().unwrap(),
        "update",
        &BTreeMap::from([(FILE.into(), rows(&[(1, "更新"), (2, "远乙"), (3, "未变更")]))]),
        true,
    )?;
    git::text(f.root(), &["push", &pr.url, &format!("{oid}:refs/heads/review")])?;
    assert!(
        pick(&mut r, json!({"word:s1:pc2":"new"}))
            .unwrap_err()
            .to_string()
            .contains("updated")
    );
    pr.info["headRefOid"] = json!(oid);
    let next = public(&Review::build(opt.clone(), None)?);
    assert_eq!(next["resume"]["choices"]["s1"], json!({"word:s1:pc2":"new"}));
    opt.target = Target::Feedback;
    let mut feedback = Review::build(opt, None)?;
    assert!(pick(&mut feedback, json!({})).is_err());
    assert!(request(&mut feedback, "feedback", json!({"event":"wrong","body":"test"})).is_err());
    Ok(())
}

#[test]
fn compare_quality_distinguishes_fixed_new_and_persistent() -> Result<()> {
    let f = Fixture::new()?;
    let r = f.review()?;
    for (before, after, status) in [
        ("「旧」", "修复", "fixed"),
        ("正常", "「新」", "introduced"),
        ("「旧」", "「新」", "both"),
    ] {
        let cards = r
            .docs
            .cards(&r.scenes["s1"], "word:s1:pc1", Some(before), Some(after), false);
        assert!(cards.iter().any(|c| c["rule"] == "jp_quote" && c["status"] == status));
    }
    Ok(())
}
