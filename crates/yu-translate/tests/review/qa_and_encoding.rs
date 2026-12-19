use std::fs;

use anyhow::Result;
use serde_json::json;
use yu_translate::review::SCENES;
use yu_translate::review::git;
use yu_translate::review::model;
use yu_translate::review::quality;

use crate::FILE;
use crate::Fixture;
use crate::pick;
use crate::public;
use crate::request;
use crate::rows;

#[test]
fn qa_and_encoding() {
    for (sample, issue) in [
        ("「错」", "jp_quote"),
        ("あ", "kana"),
        ("…", "odd_ellipsis"),
        ("！？", "bang_before_ques"),
        ("——\n", "newline_tab"),
        ("Ａ", "fullwidth_alnum"),
        ("", "empty"),
        ("😀", "gbk"),
        ("...好", "ascii_ellipsis"),
    ] {
        assert!(quality::issues(sample, "").contains(issue), "{issue}");
    }
    assert!(quality::issues("正常……", "").is_empty());
    assert!(quality::issues("　", "　").is_empty());
    assert!(quality::issues("　", "日文").contains("empty"));
    assert!(quality::issues("", "　").contains("empty"));
    assert!(quality::issues("内容", "■").contains("block_count"));
}

#[test]
fn rejects_duplicate_and_invalid_rows() {
    for data in ["{}", "[1]", "x", "{\"key\":\"k\"}\n{\"key\":\"k\"}"] {
        assert!(model::parse_rows(data.as_bytes(), FILE).is_err());
    }
}

#[test]
fn mixed_choices_restore_original_bytes() -> Result<()> {
    let f = Fixture::new()?;
    let before = String::from_utf8(f.file())?.replace('\n', "\r\n");
    fs::write(f.root().join(FILE), &before)?;
    let mut r = f.review()?;
    pick(
        &mut r,
        json!({"word:s1:pc1":"old","word:s1:pc2":"old","word:s1:pc4":"old"}),
    )?;
    assert_eq!(f.file(), rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]));
    pick(
        &mut r,
        json!({"word:s1:pc3":{"kind":"custom","base":"new","text":"补改"}}),
    )?;
    assert_eq!(f.file(), rows(&[(1, "审定译法"), (3, "补改"), (4, "新增")]));
    request(&mut r, "apply", json!({"choices":{}}))?;
    assert_eq!(f.file(), before.as_bytes());
    Ok(())
}

#[test]
fn stale_worktree_and_invalid_choices() -> Result<()> {
    let f = Fixture::new()?;
    let mut r = f.review()?;
    assert!(r.dispatch("apply", json!({})).is_err());
    for v in [
        json!({"unknown":"old"}),
        json!({"word:s1:pc1":"bad"}),
        json!({"word:s1:pc1":{"kind":"edit","base":"new","text":"错"}}),
    ] {
        assert!(pick(&mut r, v).is_err());
    }
    fs::write(f.root().join(FILE), "外部修改")?;
    assert!(pick(&mut r, json!({"word:s1:pc1":"old"})).is_err());
    assert_eq!(f.file(), "外部修改".as_bytes());
    Ok(())
}

#[test]
fn sessions_and_migration() -> Result<()> {
    let f = Fixture::new()?;
    let old = f.root().join("target/review/translation-notebook.json");
    fs::create_dir_all(old.parent().unwrap())?;
    fs::write(&old, r#"{"notes":{"k":{"body":"旧"}}}"#)?;
    let mut r = f.review()?;
    let p = public(&r);
    assert_eq!(p["notebook"]["notes"]["k"]["body"], "旧");
    let payload = json!({"revision":p["notebook"]["revision"],"notes":{"k":[{"body":"批注"}]}});
    request(&mut r, "notebook", payload.clone())?;
    assert!(request(&mut r, "notebook", payload).is_err());
    let original = f.file();
    let c = json!({"s1":{"word:s1:pc1":"old"}});
    request(&mut r, "apply", json!({"choices":c}))?;
    request(
        &mut r,
        "session",
        json!({"state":{"applied":c,"choices":c,"past":[{"disk":true}]},"preferences":{"size":20}}),
    )?;
    let mut next = f.review()?;
    let data = public(&next);
    assert_eq!(data["resume"]["choices"], c);
    assert_eq!(data["resume"]["past"][0]["disk"], true);
    assert_eq!(data["preferences"]["size"], 20);
    request(&mut next, "apply", json!({"choices":{}}))?;
    assert_eq!(original, f.file());
    Ok(())
}

#[test]
fn preview_matches_selected_commit() -> Result<()> {
    let f = Fixture::new()?;
    let mut r = f.review()?;
    let id = r.id.clone();
    let original = f.file();
    fs::write(f.root().join("other"), "keep staged")?;
    git::text(f.root(), &["add", "other", FILE])?;
    let p = json!({"choices":{"s1":{"word:s1:pc1":"new","word:s1:pc3":{"kind":"custom","base":"old","text":"补改"}}},"message":"review"});
    let preview = request(&mut r, "preview", p.clone())?;
    assert_eq!(preview["scenes"]["s1"][1][1], "原乙");
    assert_eq!(f.file(), original);
    let result = request(&mut r, "commit", p)?;
    assert_eq!(result["regenerated"], true);
    assert_ne!(id, r.id);
    assert_eq!(git::text(f.root(), &["diff", "--cached", "--name-only"])?, "other");
    assert_eq!(
        git::bytes(f.root(), &["show", &format!("HEAD:{FILE}")])?,
        rows(&[(1, "审定译法"), (2, "原乙"), (3, "补改")])
    );
    assert_eq!(f.file(), rows(&[(1, "审定译法"), (3, "补改"), (4, "新增")]));
    Ok(())
}

#[test]
fn related_decisions_share_checks_and_commit_guard() -> Result<()> {
    let f = Fixture::new()?;
    fs::write(
        f.root().join("docs/translate/contracts/glossary.md"),
        "## 机制\n| 日文 | 译法 | 级别 | 说明 |\n| --- | --- | --- | --- |\n| 解錠者 | 解锁者 | 固定 | — |\n| 個室 | 单间／房间 | 固定 | — |\n",
    )?;
    fs::write(
        f.root().join("docs/translate/contracts/terminology.md"),
        "## 关联\n| 词组 | 日文词形 |\n| --- | --- |\n| 游戏 | 解錠者、個室 |\n",
    )?;
    let mut r = f.review()?;
    assert_eq!(public(&r)["related"]["游戏"], json!(["word:s1:pc1", "word:s1:pc2"]));
    let checked = request(
        &mut r,
        "check-related",
        json!({"rows":[{"scene":"s1","key":"word:s1:pc1","text":"开锁者"},{"scene":"s1","key":"word:s1:pc2","text":"房间"}]}),
    )?;
    assert_eq!(checked["word:s1:pc1"]["cards"][0]["severity"], "hard");
    assert!(checked["word:s1:pc2"]["cards"][0]["after"].is_null());
    let err = request(
        &mut r,
        "commit",
        json!({"message":"invalid","choices":{"s1":{"word:s1:pc1":"new"}}}),
    )
    .unwrap_err();
    assert!(err.to_string().contains("解锁者"));
    Ok(())
}

#[test]
fn blocked_commit_leaves_previous_write() -> Result<()> {
    let f = Fixture::new()?;
    let mut r = f.review()?;
    pick(&mut r, json!({"word:s1:pc1":"old"}))?;
    let applied = f.file();
    let result = request(
        &mut r,
        "check",
        json!({"scene":"s1","key":"word:s1:pc3","text":"「错」"}),
    )?;
    assert_eq!(result["cards"][0]["rule"], "jp_quote");
    assert!(
        request(
            &mut r,
            "commit",
            json!({"message":"bad","choices":{"s1":{"word:s1:pc3":{"kind":"custom","base":"old","text":"「错」"}}}})
        )
        .is_err()
    );
    assert_eq!(applied, f.file());
    Ok(())
}

#[test]
fn finish_is_reversible() -> Result<()> {
    let f = Fixture::new()?;
    let mut r = f.review()?;
    let old = f.file();
    let head = git::head(f.root())?;
    assert!(
        request(
            &mut r,
            "finish",
            json!({"scene":"s1","choices":{"s1":{"word:s1:pc1":"new"}}})
        )
        .is_err()
    );
    request(
        &mut r,
        "finish",
        json!({"scene":"s1","choices":{"s1":{"word:s1:pc1":"old","word:s1:pc2":"old","word:s1:pc4":"old"}}}),
    )?;
    assert_eq!(git::head(f.root())?, head);
    assert_eq!(f.file(), git::bytes(f.root(), &["show", &format!("HEAD:{FILE}")])?);
    request(&mut r, "apply", json!({"choices":{}}))?;
    assert_eq!(f.file(), old);
    Ok(())
}

#[test]
fn embedded_layout_and_unicode_diff() -> Result<()> {
    let result = yu_translate::review::layout::preview(
        &json!({"size":20,"leading":24,"width":130,"height":54,"text":"A译文测试".repeat(4)}),
    )?;
    assert_eq!(result["pages"][0][1], json!(["译", 10, 0]));
    assert_eq!(result["pages"].as_array().unwrap().len(), 2);
    assert_eq!(
        model::diff(Some("😀甲"), Some("😀乙")),
        json!([["equal", 0, 1, 0, 1], ["replace", 1, 2, 1, 2]])
    );
    Ok(())
}

#[test]
fn stale_entries_do_not_discard_other_drafts() -> Result<()> {
    let f = Fixture::new()?;
    let mut review = f.review()?;
    let state = json!({
        "choices": {"s1":{"word:s1:pc1":"new","word:s1:pc3":"old"}},
        "drafts": {"word:s1:pc1:new":"过期","word:s1:pc3:old":"保留"}
    });
    request(
        &mut review,
        "session",
        json!({"state":state,"preferences":{},"revision":0}),
    )?;
    assert!(
        request(
            &mut review,
            "session",
            json!({"state":{},"preferences":{},"revision":0})
        )
        .is_err()
    );
    fs::write(
        f.root().join(FILE),
        rows(&[(1, "外部修改"), (3, "未变更"), (4, "新增")]),
    )?;
    let data = public(&f.review()?);
    assert_eq!(data["stale"], json!(["word:s1:pc1"]));
    assert_eq!(data["resume"]["drafts"], json!({"word:s1:pc3:old":"保留"}));
    assert_eq!(data["resume"]["choices"], json!({"s1":{"word:s1:pc3":"old"}}));
    Ok(())
}

#[test]
fn rejects_moved_head_and_invalid_messages() -> Result<()> {
    let f = Fixture::new()?;
    let mut review = f.review()?;
    let original = f.file();
    for message in [String::new(), " ".to_owned(), "a".repeat(201)] {
        assert!(
            request(
                &mut review,
                "commit",
                json!({"message":message,"choices":{"s1":{"word:s1:pc1":"new"}}})
            )
            .is_err()
        );
    }
    fs::write(f.root().join("unrelated.txt"), "engine change")?;
    git::text(f.root(), &["add", "unrelated.txt"])?;
    git::text(f.root(), &["commit", "-qm", "advance unrelated"])?;
    let preview = request(&mut review, "preview", json!({"choices":{"s1":{"word:s1:pc1":"new"}}}))?;
    assert_eq!(preview["head"], git::head(f.root())?);
    let moved_file = f.root().join(SCENES).join("s2.jsonl");
    fs::write(&moved_file, rows(&[(1, "外部译稿提交")]))?;
    git::text(f.root(), &["add", &format!("{SCENES}/s2.jsonl")])?;
    git::text(f.root(), &["commit", "-qm", "advance translation"])?;
    for route in ["commit", "preview"] {
        assert!(
            request(
                &mut review,
                route,
                json!({"message":"review","choices":{"s1":{"word:s1:pc1":"new"}}})
            )
            .is_err()
        );
    }
    assert_eq!(original, f.file());
    Ok(())
}
