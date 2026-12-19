use std::collections::BTreeMap;
use std::fs;

use anyhow::Context;
use anyhow::Result;
use serde_json::Value;
use serde_json::json;
use yu_translate::review::git;
use yu_translate::review::proposals::Target;
use yu_translate::review::server;
use yu_translate::review::workflow::Review;

use crate::FILE;
use crate::Fixture;
use crate::pr_support::pr_fixture;
use crate::public;
use crate::request;
use crate::rows;

#[test]
fn pr_sync_updates_main_and_pr_together_and_clears_committed_choices() -> Result<()> {
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let mut opt = pr_fixture(&f, bare.path())?;
    opt.target = Target::Sync;
    fs::write(f.root().join(FILE), rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]))?;
    let mut r = Review::build(opt, None)?;
    let choices = json!({
        "s1": {
            "word:s1:pc1": "new",
            "word:s1:pc2": "old",
            "word:s1:pc3": {"kind": "custom", "base": "old", "text": "手改丙"}
        }
    });
    request(
        &mut r,
        "session",
        json!({"state":{"choices":choices.clone(),"drafts":{"word:s1:pc3:old":"草稿"}},"preferences":{},"revision":0}),
    )?;
    let preview = request(&mut r, "preview", json!({"choices":choices.clone(),"target":"sync"}))?;
    assert_eq!(preview["scenes"]["s1"][0][1], "远甲");
    assert_eq!(preview["scenes"]["s1"][1][1], "原乙");
    assert_eq!(preview["scenes"]["s1"][2][1], "手改丙");
    assert_eq!(preview["sourceScenes"]["s1"][0][1], "远甲");
    assert_eq!(preview["sourceScenes"]["s1"][1][1], "原乙");
    assert_eq!(preview["sourceScenes"]["s1"][2][1], "手改丙");

    let synced = request(
        &mut r,
        "commit",
        json!({"message":"sync main and pr","choices":choices,"target":"sync","revision":1}),
    )?;
    assert_eq!(synced["target"], "sync");
    assert_eq!(synced["regenerated"], true);
    let local_oid = synced["localCommit"].as_str().unwrap();
    let source_oid = synced["sourceCommit"].as_str().unwrap();
    assert_eq!(git::head(f.root())?, local_oid);
    assert_eq!(git::text(bare.path(), &["rev-parse", "refs/heads/review"])?, source_oid);
    let expected = rows(&[(1, "远甲"), (2, "原乙"), (3, "手改丙")]);
    assert_eq!(git::bytes(f.root(), &["show", &format!("main:{FILE}")])?, expected);
    assert_eq!(git::bytes(bare.path(), &["show", &format!("review:{FILE}")])?, expected);
    assert_eq!(f.file(), expected);
    let data = public(&r);
    assert_eq!(data["lastCommit"]["local"], local_oid);
    assert_eq!(data["lastCommit"]["source"], source_oid);
    assert_eq!(data["stale"], json!([]));
    assert!(data["resume"]["choices"].as_object().is_none_or(|m| m.is_empty()));
    Ok(())
}

#[test]
fn main_commit_includes_docs_translate_changes() -> Result<()> {
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let mut opt = pr_fixture(&f, bare.path())?;
    opt.target = Target::Local;
    let docs = f.root().join("docs/translate/contracts/glossary.md");
    let mut text = fs::read_to_string(&docs)?;
    text.push_str("\n| 追加語 | 追加译 |\n");
    fs::write(&docs, &text)?;
    let mut r = Review::build(opt, None)?;
    let note = f.root().join("docs/translate/notes.md");
    fs::write(&note, "新增规范说明\n")?;
    let result = request(
        &mut r,
        "commit",
        json!({"message":"adopt and sync docs","choices":{"s1":{"word:s1:pc1":"new"}},"target":"local"}),
    )?;
    let commit = result["commit"].as_str().context("missing commit")?;
    assert_eq!(
        git::bytes(
            f.root(),
            &["show", &format!("{commit}:docs/translate/contracts/glossary.md")]
        )?,
        text.as_bytes()
    );
    assert_eq!(
        git::bytes(f.root(), &["show", &format!("{commit}:docs/translate/notes.md")])?,
        "新增规范说明\n".as_bytes()
    );
    Ok(())
}

#[test]
fn pr_sync_handles_single_side_only_changes() -> Result<()> {
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let mut opt = pr_fixture(&f, bare.path())?;
    opt.target = Target::Sync;
    let original_pr = opt.pr.as_ref().unwrap().info["headRefOid"].as_str().unwrap().to_owned();
    fs::write(f.root().join(FILE), rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]))?;
    let mut r = Review::build(opt, None)?;

    let adopt_only = request(
        &mut r,
        "commit",
        json!({"message":"adopt pc1","choices":{"s1":{"word:s1:pc1":"new"}},"target":"sync"}),
    )?;
    assert!(adopt_only["localCommit"].is_string());
    assert!(adopt_only["sourceCommit"].is_null());
    assert_eq!(
        git::text(bare.path(), &["rev-parse", "refs/heads/review"])?,
        original_pr
    );

    let main_after_adopt = git::head(f.root())?;
    let discard_only = request(
        &mut r,
        "commit",
        json!({"message":"discard pc2","choices":{"s1":{"word:s1:pc2":"old"}},"target":"sync"}),
    )?;
    assert!(discard_only["localCommit"].is_null());
    assert!(discard_only["sourceCommit"].is_string());
    assert_eq!(git::head(f.root())?, main_after_adopt);
    assert_eq!(
        git::bytes(bare.path(), &["show", &format!("review:{FILE}")])?,
        rows(&[(1, "远甲"), (2, "原乙"), (3, "未变更")])
    );
    Ok(())
}

#[test]
fn refresh_rebuilds_on_external_pr_and_worktree_updates() -> Result<()> {
    use std::io::Read;
    use std::io::Write;

    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let mut opt = pr_fixture(&f, bare.path())?;
    opt.target = Target::Sync;
    fs::write(f.root().join(FILE), rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]))?;
    let mut review = Review::build(opt.clone(), None)?;
    let http = tiny_http::Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let addr = http.server_addr().to_ip().unwrap();
    let send = |review: &mut Review, req: String| -> Result<String> {
        std::thread::scope(|s| -> Result<String> {
            let mut client = std::net::TcpStream::connect(addr)?;
            client.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
            client.write_all(req.as_bytes())?;
            let reader = s.spawn(move || -> Result<Vec<u8>> {
                let mut data = Vec::new();
                client.read_to_end(&mut data)?;
                Ok(data)
            });
            server::handle(http.recv()?, review);
            let bytes = reader.join().unwrap()?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        })
    };

    let pr = opt.pr.unwrap();
    let moved_pr = git::commit(
        f.root(),
        pr.info["headRefOid"].as_str().unwrap(),
        "remote update",
        &BTreeMap::from([(FILE.into(), rows(&[(1, "远甲新版"), (2, "远乙"), (3, "未变更")]))]),
        true,
    )?;
    git::text(f.root(), &["push", &pr.url, &format!("{moved_pr}:refs/heads/review")])?;

    let stale_body = json!({
        "reviewId": review.id,
        "choices": {"s1": {"word:s1:pc2": "new"}}
    })
    .to_string();
    let resp = send(
        &mut review,
        format!(
            "POST /api/apply HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{stale_body}",
            stale_body.len()
        ),
    )?;
    assert!(resp.starts_with("HTTP/1.1 409"));
    let body: Value = serde_json::from_str(resp.split_once("\r\n\r\n").unwrap().1)?;
    assert_eq!(body["stale"], true);

    let refresh_body = json!({
        "reviewId": review.id,
        "state": {"choices": {"s1": {"word:s1:pc2": "new"}}},
        "preferences": {},
        "revision": 0
    })
    .to_string();
    let resp = send(
        &mut review,
        format!(
            "POST /api/refresh HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{refresh_body}",
            refresh_body.len()
        ),
    )?;
    assert!(resp.starts_with("HTTP/1.1 200"));
    let data = public(&review);
    assert_eq!(data["pr"]["headRefOid"], moved_pr);
    assert_eq!(data["scenes"][0]["entries"][0]["after"], "远甲新版");
    assert_eq!(data["resume"]["choices"]["s1"], json!({"word:s1:pc2": "new"}));

    let before_get_id = review.id.clone();
    fs::write(
        f.root().join(FILE),
        rows(&[(1, "外部手改"), (2, "原乙"), (3, "未变更")]),
    )?;
    let page_resp = send(
        &mut review,
        format!("GET / HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"),
    )?;
    assert!(page_resp.starts_with("HTTP/1.1 200"));
    assert_ne!(review.id, before_get_id);
    assert_eq!(public(&review)["scenes"][0]["entries"][0]["before"], "外部手改");
    Ok(())
}
