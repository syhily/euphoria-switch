use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;
use serde_json::json;
use yu_translate::review::AUX;
use yu_translate::review::git;
use yu_translate::review::model::parse_rows;
use yu_translate::review::proposals::Target;
use yu_translate::review::server;
use yu_translate::review::storage::serialize;
use yu_translate::review::workflow::Review;

use crate::FILE;
use crate::Fixture;
use crate::load_index;
use crate::pick;
use crate::pr_support::pr_fixture;
use crate::public;
use crate::request;
use crate::rows;

#[test]
fn pr_review_rejects_foreign_files_and_pushes_only_selected_changes() -> Result<()> {
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let mut opt = pr_fixture(&f, bare.path())?;
    opt.target = Target::Source;
    let mut r = Review::build(opt, None)?;
    let prior = f.file();
    let head = git::head(f.root())?;
    fs::write(f.root().join("unrelated"), "changed")?;
    let p = json!({"message":"review","choices":{"s1":{"word:s1:pc1":"old"}}});
    assert!(request(&mut r, "apply", p.clone()).is_err());
    assert!(
        request(
            &mut r,
            "commit",
            json!({"message":"invalid","choices":{"other":{"a":"new"}}})
        )
        .is_err()
    );
    assert!(
        request(
            &mut r,
            "commit",
            json!({"message":"invalid","choices":{"s1":{"word:s1:pc1":{"kind":"custom","base":"new","text":"かな"}}}})
        )
        .is_err()
    );
    let result = request(&mut r, "commit", p)?;
    assert_eq!(
        git::text(bare.path(), &["rev-parse", "refs/heads/review"])?,
        result["commit"].as_str().unwrap()
    );
    assert_eq!(
        git::bytes(bare.path(), &["show", &format!("review:{FILE}")])?,
        rows(&[(1, "审定译法"), (2, "远乙"), (3, "未变更")])
    );
    assert_eq!(head, git::head(f.root())?);
    assert_eq!(prior, f.file());
    assert_eq!(public(&r)["pr"]["headRefOid"], result["commit"]);
    Ok(())
}

#[test]
fn embedded_page_escapes_script_tokens_and_groups_by_25() -> Result<()> {
    let f = Fixture::new()?;
    let items: Vec<_> = (1..=60).map(|n| (n, "</script>{{TITLE}} & <b>")).collect();
    fs::write(f.root().join(FILE), rows(&items))?;
    let r = f.review()?;
    let data = public(&r);
    assert_eq!(data["scenes"][0]["entries"][0]["after"], items[0].1);
    assert_eq!(data["scenes"][0]["blocks"][2]["startIndex"], 50);
    assert_eq!(data["scenes"][0]["blocks"][2]["endIndex"], 59);
    assert!(!std::str::from_utf8(&r.page)?.contains("</script>{{TITLE}}"));
    Ok(())
}

#[test]
fn http_session_checks_origin_and_serves_regenerated_review() -> Result<()> {
    use std::io::Read;
    use std::io::Write;

    let f = Fixture::new()?;
    let mut review = f.review()?;
    let http = tiny_http::Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let addr = http.server_addr().to_ip().unwrap();
    let send = |req: String| -> Result<String> {
        let mut client = std::net::TcpStream::connect(addr)?;
        client.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
        client.write_all(req.as_bytes())?;
        server::handle(http.recv()?, &mut review);
        let mut data = String::new();
        client.read_to_string(&mut data)?;
        Ok(data)
    };
    let mut send = send;
    let response = send(format!(
        "GET /api/status HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    ))?;
    let id = serde_json::from_str::<Value>(response.split_once("\r\n\r\n").unwrap().1)?["reviewId"].clone();
    let post = |host: &str| {
        let body = json!({"reviewId":id,"message":"http","choices":{"s1":{"word:s1:pc1":"new"}}}).to_string();
        format!(
            "POST /api/commit HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{host}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    };
    assert!(send(post("other.invalid"))?.starts_with("HTTP/1.1 403"));
    let api = |route: &str, choices: Value| {
        let body = json!({"reviewId":id,"message":"test","choices":{"s1":choices}}).to_string();
        format!(
            "POST /api/{route} HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    };
    let original = f.file();
    assert!(send(api("apply", json!({"word:s1:pc1":"old"})))?.starts_with("HTTP/1.1 200"));
    let applied = f.file();
    assert_ne!(original, applied);
    let invalid = json!({"word:s1:pc3":{"kind":"custom","base":"new","text":"「错」"}});
    assert!(send(api("commit", invalid))?.starts_with("HTTP/1.1 409"));
    assert_eq!(applied, f.file());
    assert!(send(api("apply", json!({})))?.starts_with("HTTP/1.1 200"));
    assert_eq!(original, f.file());
    let response = send(post(&addr.to_string()))?;
    let result = serde_json::from_str::<Value>(response.split_once("\r\n\r\n").unwrap().1)?;
    assert_eq!(result["regenerated"], true);
    assert_ne!(result["reviewId"], id);
    assert_eq!(public(&review)["lastCommit"]["hash"], result["commit"]);
    Ok(())
}

#[test]
fn contract_changes_reopen_only_affected_rows() -> Result<()> {
    let f = Fixture::new()?;
    let path = f.root().join("docs/translate/contracts/glossary.md");
    let raw = "## 机制\n| 日文 | 译法 | 级别 | 说明 |\n| 解錠者 | 手改 | 固定 | 人物 |\n";
    fs::write(&path, raw)?;
    let mut r = f.review()?;
    let key = "word:s1:pc1";
    let state = json!({"choices":{"s1":{key:{"kind":"custom","base":"new","text":"手改"}}},"locks":{key:true},"checks":{key:{"cold":true},"word:s1:pc3":{"cold":true}},"finished":{"s1":"done"},"riskChecks":{key:"手改"},"drafts":{"word:s1:pc1:new":"另一份"},"issueStates":{"qa:s1:word:s1:pc1:old":"intentional"}});
    request(&mut r, "session", json!({"state":state,"preferences":{}}))?;
    fs::write(&path, format!("\n{raw}"))?;
    assert!(public(&f.review()?)["resume"]["ruleReview"].is_null());
    fs::write(&path, raw.replace("手改", "新译"))?;
    assert!(pick(&mut r, json!({key:"new"})).is_err());
    let mut next = f.review()?;
    let mut resume = public(&next)["resume"].take();
    assert_eq!(resume["ruleReview"][key]["status"], "明确违反");
    assert_eq!(resume["ruleReview"].as_object().unwrap().len(), 1);
    assert!(resume["checks"][key].is_null());
    assert_eq!(resume["checks"]["word:s1:pc3"]["cold"], true);
    for group in ["drafts", "choices", "locks"] {
        assert_eq!(resume[group], state[group]);
    }
    for group in ["issueStates", "riskChecks", "finished"] {
        assert_eq!(resume[group], json!({}));
    }
    request(&mut next, "session", json!({"state":resume,"preferences":{}}))?;
    let mut pending = f.review()?;
    assert_eq!(public(&pending)["resume"]["ruleReview"], resume["ruleReview"]);
    resume["ruleReview"] = json!({});
    request(&mut pending, "session", json!({"state":resume,"preferences":{}}))?;
    assert_eq!(public(&f.review()?)["resume"]["ruleReview"], json!({}));
    fs::write(&path, "## 机制\n")?;
    assert_eq!(public(&f.review()?)["resume"]["ruleReview"][key]["status"], "需重审");
    Ok(())
}

#[test]
fn paired_choices_check_work_and_head_separately() -> Result<()> {
    let mut f = Fixture::new()?;
    let choice = "choice:s1:pc1:arg0";
    let literal = "literal:s1:pc2:w1:s0";
    for (path, k) in AUX.into_iter().zip([choice, literal]) {
        let file = f.root().join(path);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(
            file.with_extension("jp.jsonl"),
            serialize(&[json!({"key":k,"script_id":1,"text":"選ぶ"})]),
        )?;
        fs::write(file, serialize(&[json!({"key":k,"translation":"选"})]))?;
    }
    git::text(
        f.root(),
        &[
            "add",
            "localization/translate/choices",
            "localization/translate/literals",
        ],
    )?;
    git::text(f.root(), &["commit", "-qm", "choices"])?;
    f.opt.paths = vec![AUX[0].into()];
    let mut review = f.review()?;
    let custom = json!({"kind":"custom","base":"new","text":"选择"});
    let single = json!({"choices":{choice:custom}});
    assert!(request(&mut review, "apply", json!({"choices":single})).is_err());
    let both = json!({"choices":{choice:custom},"literals":{literal:custom}});
    request(&mut review, "apply", json!({"choices":both}))?;
    request(&mut review, "apply", json!({"choices":{}}))?;
    fs::write(
        f.root().join(AUX[1]),
        serialize(&[json!({"key":literal,"translation":"选择"})]),
    )?;
    let mut r = f.review()?;
    request(&mut r, "apply", json!({"choices":single}))?;
    assert!(
        request(&mut r, "commit", json!({"message":"partial","choices":single}))
            .unwrap_err()
            .to_string()
            .contains("match exactly")
    );
    Ok(())
}

#[test]
fn address_drift_preserves_speaker_and_turns() -> Result<()> {
    let docs = load_index(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").as_path())?;
    let rows = rows(&[
        (1, "惠辅：“白夜同学。”"),
        (2, "惠辅：“凛音。”"),
        (3, "叶：“白夜同学。”"),
    ]);
    let jp = BTreeMap::from([
        ("word:s1:pc1".into(), "恵輔「白夜さん」".into()),
        ("word:s1:pc2".into(), "恵輔「白夜さん」".into()),
        ("word:s1:pc3".into(), "叶「白夜さん」".into()),
    ]);
    let mut multiple = jp.clone();
    multiple.insert("word:s1:pc1".into(), "恵輔「白夜さん、真中さん」".into());
    assert_eq!(
        docs.addresses(&parse_rows(&rows, "test")?, &multiple)["word:s1:pc1"].len(),
        2
    );
    let warnings = docs.address_warnings(&parse_rows(&rows, "test")?, &jp);
    assert_eq!(warnings.len(), 1);
    assert!(warnings["word:s1:pc2"].contains("word:s1:pc1"));
    assert!(docs.recommended("クリア").any(|id| id == "case:clear"));
    Ok(())
}

#[test]
fn staged_snapshot_uses_the_index_even_with_partial_edits() -> Result<()> {
    let f = Fixture::new()?;
    let path = "docs/translate/contracts/glossary.md";
    let original = fs::read(f.root().join(path))?;
    let staged = b"| damaged table";
    fs::write(f.root().join(path), staged)?;
    git::text(f.root(), &["add", "--", path])?;
    fs::write(f.root().join(path), &original)?;
    let index = tempfile::tempdir()?;
    let head = tempfile::tempdir()?;
    git::export_translation(f.root(), None, index.path())?;
    git::export_translation(f.root(), Some("HEAD"), head.path())?;
    assert_eq!(fs::read(index.path().join(path))?, staged);
    assert_eq!(fs::read(head.path().join(path))?, original);
    assert_eq!(fs::read(f.root().join(path))?, original);
    assert_ne!(fs::read(index.path().join(FILE))?, f.file());
    Ok(())
}
