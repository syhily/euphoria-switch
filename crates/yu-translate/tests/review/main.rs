use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use yu_translate::review::model::parse_rows;
use yu_translate::review::proposals::Target;
mod documents;
mod layout;
use std::fs;
use std::path::Path;
use yu_translate::review::storage::serialize;
use yu_translate::review::workflow::Review;
use yu_translate::review::*;
const FILE: &str = "switch/assets/translate/scenes/s1.jsonl";
struct Fixture {
    dir: tempfile::TempDir,
    opt: Options,
}
impl Fixture {
    fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["config", "user.email", "review@example.com"],
            vec!["config", "user.name", "Review Test"],
            vec!["config", "commit.gpgSign", "false"],
        ] {
            git::text(root, &args)?;
        }
        let docs = root.join("docs/translate/contracts");
        fs::create_dir_all(&docs)?;
        fs::write(
            docs.join("scenes.md"),
            "## 分段索引\n### seg01\n| 场景 | H 行 | 主要说话人 | 样例 key |\n| --- | ---: | --- | --- |\n| s1 | 0 | 惠辅 | `word:s1:pc1` |\n",
        )?;
        fs::write(
            docs.join("glossary.md"),
            "## 游戏机制与播报\n| 解錠 | 解锁 |\n| 解錠者／個室 | 解锁者／单间。说明 |\n",
        )?;
        fs::write(
            docs.join("decisions.md"),
            "## 机制\n- s1:pc1–2 对照\n\n## 扫描提示词\n<!-- yu:table decisions.scan -->\n\n| 类别 | 类型 | 模式 | 提示 |\n| --- | --- | --- | --- |\n| idiom | 字面 | 言葉を失 | 说不出话 |\n\n<!-- yu:end -->\n",
        )?;
        fs::write(
            docs.join("examples.md"),
            "## 惠辅\n### 正例\n- `word:s1:pc1`\n  > 审定译法\n  —— 理由\n",
        )?;
        fs::create_dir_all(root.join(SCENES))?;
        fs::write(
            root.join(FILE).with_extension("jp.jsonl"),
            serialize(&[
                json!({"key":"word:s1:pc1","japanese":"解錠者"}),
                json!({"key":"word:s1:pc2","japanese":"個室"}),
            ]),
        )?;
        fs::write(
            root.join(FILE).with_extension("human.jsonl"),
            serialize(&[json!({"key":"word:s1:pc1","human":"旧人工"})]),
        )?;
        fs::write(
            root.join(FILE),
            rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]),
        )?;
        git::text(root, &["add", "."])?;
        git::text(root, &["commit", "-qm", "base"])?;
        fs::write(
            root.join(FILE),
            rows(&[(1, "审定译法"), (3, "未变更"), (4, "新增")]),
        )?;
        let mut opt = Options::new(root.into());
        opt.partial_contracts = Some(checks_contract());
        opt.paths.push(SCENES.into());
        opt.output = root.join("target/page.html");
        Ok(Self { dir, opt })
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn review(&self) -> Result<Review> {
        Review::build(self.opt.clone(), None)
    }
    fn file(&self) -> Vec<u8> {
        fs::read(self.root().join(FILE)).unwrap()
    }
}
fn checks_contract() -> String {
    fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/translate/contracts/checks.md"
    ))
    .unwrap()
}

fn load_index(root: &Path) -> Result<yu_translate::review::documents::Index> {
    yu_translate::review::documents::Index::load_partial(root, &checks_contract())
}

fn rows(pairs: &[(usize, &str)]) -> Vec<u8> {
    serialize(
        &pairs
            .iter()
            .map(|(pc, text)| json!({"key":format!("word:s1:pc{pc}"),"translation":text,"pc":pc}))
            .collect::<Vec<_>>(),
    )
}
fn public(review: &Review) -> Value {
    let page = std::str::from_utf8(&review.page).unwrap();
    serde_json::from_str(
        page.split_once("<script id=\"review-data\" type=\"application/json\">")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0,
    )
    .unwrap()
}
fn request(r: &mut Review, route: &str, mut p: Value) -> Result<Value> {
    p["reviewId"] = json!(r.id);
    r.dispatch(route, p)
}
fn pick(r: &mut Review, choices: Value) -> Result<Value> {
    request(r, "apply", json!({"choices":{"s1":choices}}))
}
#[test]
fn builds_full_and_changed_scenes() -> Result<()> {
    let f = Fixture::new()?;
    let a = f.review()?;
    let p = public(&a);
    let s = &p["scenes"][0];
    assert_eq!(p["resume"], json!({"applied":{}}));
    assert_eq!(p["preferences"], json!({}));
    assert_eq!(s["changeCount"], 3);
    assert_eq!(s["entries"][1]["changed"], false);
    assert_eq!(s["entries"][0]["japanese"], "解錠者");
    assert_eq!(s["entries"][0]["human"], "旧人工");
    assert!(s["entries"][1]["human"].is_null());
    assert_ne!(a.id, f.review()?.id);
    assert_eq!(s["blocks"][0]["endIndex"], 3);
    fs::write(
        f.root().join(FILE),
        git::bytes(f.root(), &["show", &format!("HEAD:{FILE}")])?,
    )?;
    assert_eq!(public(&f.review()?)["scenes"][0]["changeCount"], 0);
    Ok(())
}
#[test]
fn references_are_precise() -> Result<()> {
    let f = Fixture::new()?;
    let p = public(&f.review()?);
    let s = &p["scenes"][0];
    let c = s["entries"][0]["constraints"].as_array().unwrap();
    let terms: Vec<_> = c.iter().filter(|v| v["kind"] == "term").collect();
    assert_eq!(terms.len(), 1);
    assert_eq!(terms[0]["expected"], "解锁者");
    assert_eq!(
        p["constraints"]["documents"][terms[0]["doc"].as_str().unwrap()]["line"],
        3
    );
    assert!(c.iter().any(|v| v["kind"] == "decision"));
    assert!(c.iter().any(|v| v["kind"] == "example"));
    assert_eq!(s["voiceGuides"][0]["examples"][0]["text"], "审定译法");
    assert_eq!(p["corpus"][0][3].as_array().unwrap().len(), 3);
    Ok(())
}
#[test]
fn guides_follow_table_scope_and_local_coordinates() -> Result<()> {
    let f = Fixture::new()?;
    let dir = f.root().join("docs/translate/contracts");
    fs::write(dir.join("scenes.md"),"## 剧情阶段\n| 阶段 | 场号范围 | 剧情 | 对读重点 |\n| 大场 | 1–5、7 | 过场 | 回顾 |\n| 支线 | 1–2 | 改称 | 先称姓 |\n## 关键场景\n| 场景 | 类型 | 事件 | 审校要点 |\n| s1 | H | 甲 · 问答 | pc1、3 放慢，接 s2:pc4 |\n| s2–3 | 情感 | 争执 | 接 s1 |\n")?;
    fs::write(
        dir.join("h-scene-review.md"),
        "## 甲与乙\n| s1 → s3 | 先急后缓 |\n",
    )?;
    fs::write(
        dir.join("voices.md"),
        "## 主要角色\n| 角色 | 身份 | 常用口吻 | 情绪与阶段变化 | 关联名签 |\n| 甲 | 学生 | 轻声 | 逐渐平静 | 甲同学 |\n",
    )?;
    fs::write(
        dir.join("voice-decisions.md"),
        "## 甲\n| 场景 | 类型 | 审校要点 |\n| s1 | 转折 | pc1 先问，接 s2:pc4，pc3 回应 |\n| s2 | 细读 | pc4 接话 |\n",
    )?;
    let review = f.review()?;
    let docs = &review.docs;
    assert_eq!(docs.stage(1), "支线");
    assert_eq!(docs.stage(7), "大场");
    assert!(docs.has_guide(1, "key") && !docs.emotional(1) && docs.emotional(2));
    assert!(!docs.has_guide(2, "sequence") && docs.has_guide(3, "sequence"));
    assert!(docs.guides(88).is_empty());
    let page = public(&review);
    let scene = &page["scenes"][0];
    assert_eq!(scene["hReview"], true);
    assert_eq!(scene["hLines"], 0);
    assert_eq!(scene["guides"][0], "scenes.md:L7");
    let guide = &scene["voiceGuides"][0];
    assert_eq!(guide["character"], "甲");
    assert_eq!(guide["summary"], "轻声");
    assert_eq!(guide["cases"], json!(["voice-decisions.md:L3"]));
    assert_eq!(docs.references("word:s2:pc4"), &["voice-decisions.md:L4"]);
    assert!(!docs
        .references("word:s2:pc3")
        .contains(&"voice-decisions.md:L3".to_string()));
    assert_eq!(docs.speaker_names("？？？／甲同学「……」"), vec!["甲"]);
    let cards = |i: usize| scene["entries"][i]["constraints"].as_array().unwrap();
    for i in [0, 1] {
        assert!(cards(i).iter().any(|c| c["kind"] == "focus"));
        let voice = cards(i).iter().find(|c| c["kind"] == "voice").unwrap();
        assert_eq!(
            page["constraints"]["documents"][voice["doc"].as_str().unwrap()]["excerpt"],
            "pc1 先问，接 s2:pc4，pc3 回应"
        );
    }
    assert!(!cards(2)
        .iter()
        .any(|c| c["kind"] == "focus" || c["kind"] == "voice"));
    Ok(())
}
#[test]
fn voice_profiles_follow_speakers_fragments_and_explicit_cases() -> Result<()> {
    let f = Fixture::new()?;
    let docs = f.root().join("docs/translate/contracts");
    let profiles="## 主要角色\n| 角色 | 身份 | 常用口吻 | 情绪与阶段变化 | 关联名签 |\n| 叶 | 同学 | 轻声 | 急切 | 小叶 |\n| 梨香 | 后辈 | 试探 | 迟疑 | 莉佳、リカ |\n";
    fs::write(docs.join("voices.md"), profiles)?;
    let table = "## 叶\n| 场景 | 类型 | 审校要点 |\n| s1 | 细读 | pc1–3 问候。 |\n";
    fs::write(docs.join("voice-decisions.md"), table)?;
    let mut rows = parse_rows(&f.file(), FILE)?;
    for (r, line) in rows.iter_mut().zip([1, 1, 2]) {
        r["line"] = json!(line);
    }
    fs::write(f.root().join(FILE), serialize(&rows))?;
    fs::write(
        f.root().join(FILE).with_extension("jp.jsonl"),
        serialize(&[
            json!({"key":"word:s1:pc1","japanese":"リカ「"}),
            json!({"key":"word:s1:pc4","japanese":"叶と合歓「"}),
        ]),
    )?;
    let review = f.review()?;
    let page = public(&review);
    let scene = &page["scenes"][0];
    assert_eq!(scene["voiceGuides"][0]["character"], "叶");
    for i in [0, 1] {
        assert_eq!(scene["entries"][i]["characters"], json!(["梨香"]));
    }
    assert_eq!(review.docs.speaker_names("梨香＆叶「"), vec!["梨香", "叶"]);
    assert_eq!(review.docs.speaker_names("？？？／小叶「"), vec!["叶"]);
    assert!(review
        .docs
        .references("word:s1:pc2")
        .contains(&"voice-decisions.md:L3".into()));
    fs::write(
        docs.join("voice-decisions.md"),
        table.replace("## 叶", "## 未知"),
    )?;
    assert!(load_index(f.root()).is_err());
    fs::write(
        docs.join("voice-decisions.md"),
        table.replace("pc1–3", "pc99"),
    )?;
    let index = load_index(f.root())?;
    assert!(index
        .check_voices(&Default::default())
        .unwrap_err()
        .to_string()
        .contains("pc99"));
    Ok(())
}
#[test]
fn links_sources_and_preserves_scope_and_ambiguous_terms() -> Result<()> {
    let f = Fixture::new()?;
    let dir = f.root().join("docs/translate/contracts");
    fs::write(
        dir.join("scenes.md"),
        "## 路线\n| 路线 | 场号范围 |\n| 支线 | 1–3 |\n",
    )?;
    fs::write(
        dir.join("h-scene-review.md"),
        "## 连读\n| s1 → s3 | pc1 开头。s3:pc4 回应。 |\n",
    )?;
    fs::write(
        dir.join("decisions.md"),
        "### 场（s1）\n- pc1 接 s2:pc9。pc3 对照 s4、5。\n未标坐标的句子\n",
    )?;
    fs::write(
        dir.join("glossary.md"),
        "## 称呼\n| 解錠者（甲） | 甲 |\n| 解錠者（乙） | 乙 |\n## H 场景口语化用词\n| 個室 | 单间 | 日文 |\n",
    )?;
    let r = f.review()?;
    assert_eq!(r.docs.references("word:s1:pc3"), &["decisions.md:L2"]);
    assert!(r.docs.references("word:s2:pc3").is_empty());
    assert_eq!(r.docs.references("word:s2:pc9"), &["decisions.md:L2"]);
    assert_eq!(r.docs.references("s4"), &["decisions.md:L2"]);
    assert_eq!(r.docs.references("s4"), r.docs.references("s5"));
    assert_eq!(r.docs.references("word:s3:pc4"), &["h-scene-review.md:L2"]);
    let p = public(&r);
    assert!(
        p["constraints"]["sources"]["docs/translate/contracts/decisions.md"]
            .as_str()
            .unwrap()
            .contains("未标坐标")
    );
    let scene = &p["scenes"][0];
    assert_eq!(scene["route"], "支线");
    assert_eq!(scene["hReview"], false);
    let cards = scene["entries"][0]["constraints"].as_array().unwrap();
    assert!(cards.iter().any(|c| c["kind"] == "sequence"));
    let terms: Vec<_> = cards.iter().filter(|c| c["kind"] == "term").collect();
    assert_eq!(terms.len(), 2);
    assert_ne!(terms[0]["id"], terms[1]["id"]);
    assert!(scene["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["pc"] == 2
            && e["constraints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["expected"] == "单间")));
    Ok(())
}
#[test]
fn grouped_quotes_require_matching_text_and_explicit_endpoints() -> Result<()> {
    let f = Fixture::new()?;
    fs::write(
        f.root().join("docs/translate/contracts/examples.md"),
        "## 惠辅\n### 正例\n- `word:s1:pc1`–`pc3`、`word:s2:pc4`\n  > 甲\n  > 乙\n  —— 说明\n",
    )?;
    let docs = load_index(f.root())?;
    let mut current = BTreeMap::from([("word:s1:pc1", (0, "甲")), ("word:s1:pc3", (1, "乙"))]);
    assert!(docs.approved_rows(&current).is_empty());
    current.insert("word:s2:pc4", (2, "甲乙"));
    assert_eq!(docs.approved_rows(&current).len(), 3);
    current.insert("word:s1:pc3", (1, "丙"));
    assert!(docs.approved_rows(&current).is_empty());
    Ok(())
}
#[test]
fn scene_samples_and_replays_use_exact_keys() -> Result<()> {
    let f = Fixture::new()?;
    let path = f.root().join("docs/translate/contracts/scenes.md");
    let md = fs::read_to_string(&path)?.replace("word:s1:pc1", "word:s1:pc3");
    fs::write(&path,format!("{md}\n## 逐句关联\n| 核对方式 | 事件 | 对应 key | 取舍依据 |\n| --- | --- | --- | --- |\n| 逐字 | 回放 | `word:s1:pc1`、`word:s1:pc3` | 同句 |\n| 对读 | 称呼 | `word:s1:pc3`、`word:s1:pc4` | 允许变体 |\n"))?;
    let r = f.review()?;
    let p = public(&r);
    assert_eq!(p["scenes"][0]["sampleKey"], "word:s1:pc3");
    assert_eq!(p["scenes"][0]["sample"], "未变更");
    assert_eq!(p["sceneLinks"].as_array().unwrap().len(), 2);
    assert_eq!(r.docs.mismatches(&r.scenes["s1"].work).len(), 1);
    assert!(r
        .check_replays(&serde_json::from_value(
            json!({"s1":{"word:s1:pc1":"new"}})
        )?)
        .is_err());
    r.check_replays(&serde_json::from_value(
        json!({"s1":{"word:s1:pc1":"new","word:s1:pc3":{"kind":"custom","base":"new","text":"审定译法"}}}),
    )?)?;
    fs::write(&path, md.replace("word:s1:pc3", "word:s2:pc3"))?;
    assert!(load_index(f.root()).is_err());
    Ok(())
}
#[test]
fn manuscript_numbers_follow_record_order_across_fragments() -> Result<()> {
    let f = Fixture::new()?;
    let earlier = f.root().join(SCENES).join("s0.jsonl");
    fs::write(
        &earlier,
        serialize(
            &(0..100)
                .map(|n| json!({"key":format!("word:s0:pc{n}"),"translation":"前文"}))
                .collect::<Vec<_>>(),
        ),
    )?;
    let mut rows = parse_rows(&f.file(), FILE)?;
    for (row, line) in rows.iter_mut().zip([1, 1, 2]) {
        row["line"] = json!(line);
    }
    fs::write(f.root().join(FILE), serialize(&rows))?;
    let page = public(&f.review()?);
    let scene = page["scenes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "s1")
        .unwrap();
    let entries = &scene["entries"];
    assert_eq!(entries[0]["globalLine"], 101);
    assert_eq!(entries[1]["globalLine"], 102);
    assert_eq!(entries[2]["globalLine"], 103);
    assert!(entries[3]["globalLine"].is_null());
    Ok(())
}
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
    assert_eq!(
        git::text(f.root(), &["diff", "--cached", "--name-only"])?,
        "other"
    );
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
    fs::write(f.root().join("docs/translate/contracts/glossary.md"),"## 机制\n| 日文 | 译法 | 级别 | 说明 |\n| --- | --- | --- | --- |\n| 解錠者 | 解锁者 | 固定 | — |\n| 個室 | 单间／房间 | 固定 | — |\n")?;
    fs::write(
        f.root().join("docs/translate/contracts/terminology.md"),
        "## 关联\n| 词组 | 日文词形 |\n| --- | --- |\n| 游戏 | 解錠者、個室 |\n",
    )?;
    let mut r = f.review()?;
    assert_eq!(
        public(&r)["related"]["游戏"],
        json!(["word:s1:pc1", "word:s1:pc2"])
    );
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
    assert!(request(
        &mut r,
        "commit",
        json!({"message":"bad","choices":{"s1":{"word:s1:pc3":{"kind":"custom","base":"old","text":"「错」"}}}})
    )
    .is_err());
    assert_eq!(applied, f.file());
    Ok(())
}
#[test]
fn finish_is_reversible() -> Result<()> {
    let f = Fixture::new()?;
    let mut r = f.review()?;
    let old = f.file();
    let head = git::head(f.root())?;
    assert!(request(
        &mut r,
        "finish",
        json!({"scene":"s1","choices":{"s1":{"word:s1:pc1":"new"}}})
    )
    .is_err());
    request(
        &mut r,
        "finish",
        json!({"scene":"s1","choices":{"s1":{"word:s1:pc1":"old","word:s1:pc2":"old","word:s1:pc4":"old"}}}),
    )?;
    assert_eq!(git::head(f.root())?, head);
    assert_eq!(
        f.file(),
        git::bytes(f.root(), &["show", &format!("HEAD:{FILE}")])?
    );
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
    assert!(request(
        &mut review,
        "session",
        json!({"state":{},"preferences":{},"revision":0})
    )
    .is_err());
    fs::write(
        f.root().join(FILE),
        rows(&[(1, "外部修改"), (3, "未变更"), (4, "新增")]),
    )?;
    let data = public(&f.review()?);
    assert_eq!(data["stale"], json!(["word:s1:pc1"]));
    assert_eq!(data["resume"]["drafts"], json!({"word:s1:pc3:old":"保留"}));
    assert_eq!(
        data["resume"]["choices"],
        json!({"s1":{"word:s1:pc3":"old"}})
    );
    Ok(())
}

#[test]
fn rejects_moved_head_and_invalid_messages() -> Result<()> {
    let f = Fixture::new()?;
    let mut review = f.review()?;
    let original = f.file();
    for message in [String::new(), " ".to_owned(), "a".repeat(201)] {
        assert!(request(
            &mut review,
            "commit",
            json!({"message":message,"choices":{"s1":{"word:s1:pc1":"new"}}})
        )
        .is_err());
    }
    fs::write(f.root().join("unrelated.txt"), "engine change")?;
    git::text(f.root(), &["add", "unrelated.txt"])?;
    git::text(f.root(), &["commit", "-qm", "advance unrelated"])?;
    let preview = request(
        &mut review,
        "preview",
        json!({"choices":{"s1":{"word:s1:pc1":"new"}}}),
    )?;
    assert_eq!(preview["head"], git::head(f.root())?);
    let moved_file = f.root().join(SCENES).join("s2.jsonl");
    fs::write(&moved_file, rows(&[(1, "外部译稿提交")]))?;
    git::text(f.root(), &["add", &format!("{SCENES}/s2.jsonl")])?;
    git::text(f.root(), &["commit", "-qm", "advance translation"])?;
    for route in ["commit", "preview"] {
        assert!(request(
            &mut review,
            route,
            json!({"message":"review","choices":{"s1":{"word:s1:pc1":"new"}}})
        )
        .is_err());
    }
    assert_eq!(original, f.file());
    Ok(())
}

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
    assert!(request(
        &mut r,
        "commit",
        json!({"message":"invalid","choices":{"other":{"a":"new"}}})
    )
    .is_err());
    assert!(request(
        &mut r,
        "commit",
        json!({"message":"invalid","choices":{"s1":{"word:s1:pc1":{"kind":"custom","base":"new","text":"かな"}}}})
    )
    .is_err());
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
    use std::io::{Read, Write};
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
    let id = serde_json::from_str::<Value>(response.split_once("\r\n\r\n").unwrap().1)?["reviewId"]
        .clone();
    let post = |host: &str| {
        let body = json!({"reviewId":id,"message":"http","choices":{"s1":{"word:s1:pc1":"new"}}})
            .to_string();
        format!("POST /api/commit HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{host}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len())
    };
    assert!(send(post("other.invalid"))?.starts_with("HTTP/1.1 403"));
    let api = |route: &str, choices: Value| {
        let body = json!({"reviewId":id,"message":"test","choices":{"s1":choices}}).to_string();
        format!("POST /api/{route} HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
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
    request(
        &mut next,
        "session",
        json!({"state":resume,"preferences":{}}),
    )?;
    let mut pending = f.review()?;
    assert_eq!(
        public(&pending)["resume"]["ruleReview"],
        resume["ruleReview"]
    );
    resume["ruleReview"] = json!({});
    request(
        &mut pending,
        "session",
        json!({"state":resume,"preferences":{}}),
    )?;
    assert_eq!(public(&f.review()?)["resume"]["ruleReview"], json!({}));
    fs::write(&path, "## 机制\n")?;
    assert_eq!(
        public(&f.review()?)["resume"]["ruleReview"][key]["status"],
        "需重审"
    );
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
            "switch/assets/translate/choices",
            "switch/assets/translate/literals",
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
    assert!(request(
        &mut r,
        "commit",
        json!({"message":"partial","choices":single})
    )
    .unwrap_err()
    .to_string()
    .contains("match exactly"));
    Ok(())
}

#[test]
fn address_drift_preserves_speaker_and_turns() -> Result<()> {
    let docs = load_index(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
    )?;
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
        assert_eq!(
            data["documents"][id]["path"],
            "docs/translate/contracts/checks.md"
        );
    }
    for name in [
        "README.md",
        "translation-style.md",
        "style-guide.md",
        "notes.md",
    ] {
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
    fs::write(
        &checks,
        fs::read_to_string(&checks)?.replace("| compare |", "| cold |"),
    )?;
    assert!(initial.verify_files(temp.path()).is_err());
    assert!(load_index(temp.path()).is_err());
    Ok(())
}

fn pr_fixture(f: &Fixture, remote: &Path) -> Result<Options> {
    let mut opt = f.opt.clone();
    opt.base = git::head(f.root())?;
    let files = BTreeMap::from([
        (
            FILE.to_string(),
            rows(&[(1, "远甲"), (2, "远乙"), (3, "未变更")]),
        ),
        ("unrelated".into(), b"foreign".to_vec()),
        (
            "docs/translate/contracts/glossary.md".into(),
            b"invalid".to_vec(),
        ),
    ]);
    let oid = git::commit(f.root(), &opt.base, "remote", &files, true)?;
    git::text(
        f.root(),
        &[
            "push",
            remote.to_str().unwrap(),
            &format!("{oid}:refs/heads/review"),
        ],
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
    assert!(pick(
        &mut r,
        json!({"word:s1:pc1":{"kind":"custom","base":"new","text":"かな"}})
    )
    .is_err());
    let selected = json!({"word:s1:pc1":"new","word:s1:pc2":"old"});
    pick(&mut r, selected.clone())?;
    assert_eq!(
        f.file(),
        rows(&[(1, "远甲"), (2, "本地保留"), (3, "本地独有")])
    );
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
    assert_eq!(
        f.file(),
        rows(&[(1, "远甲"), (2, "本地保留"), (3, "本地独有")])
    );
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
    let original_pr = opt.pr.as_ref().unwrap().info["headRefOid"]
        .as_str()
        .unwrap()
        .to_owned();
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
    assert_eq!(
        git::text(bare.path(), &["rev-parse", "review"])?,
        original_pr
    );

    let preview = request(
        &mut r,
        "preview",
        json!({"choices":selected.clone(),"target":"source"}),
    )?;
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
    fs::write(
        f.root().join(FILE),
        rows(&[(1, "远甲"), (2, "原乙"), (3, "未变更")]),
    )?;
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
        &BTreeMap::from([(
            FILE.into(),
            rows(&[(1, "更新"), (2, "远乙"), (3, "未变更")]),
        )]),
        true,
    )?;
    git::text(
        f.root(),
        &["push", &pr.url, &format!("{oid}:refs/heads/review")],
    )?;
    assert!(pick(&mut r, json!({"word:s1:pc2":"new"}))
        .unwrap_err()
        .to_string()
        .contains("updated"));
    pr.info["headRefOid"] = json!(oid);
    let next = public(&Review::build(opt.clone(), None)?);
    assert_eq!(
        next["resume"]["choices"]["s1"],
        json!({"word:s1:pc2":"new"})
    );
    opt.target = Target::Feedback;
    let mut feedback = Review::build(opt, None)?;
    assert!(pick(&mut feedback, json!({})).is_err());
    assert!(request(
        &mut feedback,
        "feedback",
        json!({"event":"wrong","body":"test"})
    )
    .is_err());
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
        let cards = r.docs.cards(
            &r.scenes["s1"],
            "word:s1:pc1",
            Some(before),
            Some(after),
            false,
        );
        assert!(cards
            .iter()
            .any(|c| c["rule"] == "jp_quote" && c["status"] == status));
    }
    Ok(())
}

#[test]
fn pr_sync_updates_main_and_pr_together_and_clears_committed_choices() -> Result<()> {
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let mut opt = pr_fixture(&f, bare.path())?;
    opt.target = Target::Sync;
    fs::write(
        f.root().join(FILE),
        rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]),
    )?;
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
    let preview = request(
        &mut r,
        "preview",
        json!({"choices":choices.clone(),"target":"sync"}),
    )?;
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
    assert_eq!(
        git::text(bare.path(), &["rev-parse", "refs/heads/review"])?,
        source_oid
    );
    let expected = rows(&[(1, "远甲"), (2, "原乙"), (3, "手改丙")]);
    assert_eq!(
        git::bytes(f.root(), &["show", &format!("main:{FILE}")])?,
        expected
    );
    assert_eq!(
        git::bytes(bare.path(), &["show", &format!("review:{FILE}")])?,
        expected
    );
    assert_eq!(f.file(), expected);
    let data = public(&r);
    assert_eq!(data["lastCommit"]["local"], local_oid);
    assert_eq!(data["lastCommit"]["source"], source_oid);
    assert_eq!(data["stale"], json!([]));
    assert!(data["resume"]["choices"]
        .as_object()
        .is_none_or(|m| m.is_empty()));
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
            &[
                "show",
                &format!("{commit}:docs/translate/contracts/glossary.md")
            ]
        )?,
        text.as_bytes()
    );
    assert_eq!(
        git::bytes(
            f.root(),
            &["show", &format!("{commit}:docs/translate/notes.md")]
        )?,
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
    let original_pr = opt.pr.as_ref().unwrap().info["headRefOid"]
        .as_str()
        .unwrap()
        .to_owned();
    fs::write(
        f.root().join(FILE),
        rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]),
    )?;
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
    use std::io::{Read, Write};
    let f = Fixture::new()?;
    let bare = tempfile::tempdir()?;
    git::text(bare.path(), &["init", "--bare", "-q"])?;
    let mut opt = pr_fixture(&f, bare.path())?;
    opt.target = Target::Sync;
    fs::write(
        f.root().join(FILE),
        rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]),
    )?;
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
        &BTreeMap::from([(
            FILE.into(),
            rows(&[(1, "远甲新版"), (2, "远乙"), (3, "未变更")]),
        )]),
        true,
    )?;
    git::text(
        f.root(),
        &["push", &pr.url, &format!("{moved_pr}:refs/heads/review")],
    )?;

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
    assert_eq!(
        data["resume"]["choices"]["s1"],
        json!({"word:s1:pc2": "new"})
    );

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
    assert_eq!(
        public(&review)["scenes"][0]["entries"][0]["before"],
        "外部手改"
    );
    Ok(())
}

#[test]
fn entry_signatures_match_the_legacy_canonical_form() {
    use yu_translate::review::storage::{canonical, signature};
    let key = "word:s1:pc1";
    let row = |text: &str, pc: Value| json!({"key":key,"translation":text,"pc":pc,"line":1,"script_id":3,"source":null});
    let tricky = "「引号\"\\\t\r\n\u{1}\u{1f}\u{7f}中文😀€\u{2028}\u{feff}";
    for (before, after, jp, offer) in [
        (Some(row("原甲", json!(1))), None, Some("解錠者"), None),
        (
            Some(row(tricky, json!(-3))),
            Some(row("审定\u{3000}译法", json!(1.5))),
            None,
            Some(json!({"status":"PR 修改","ancestor":tricky,"blocked":false,"source":null})),
        ),
        (
            None,
            Some(json!({"nested":[1,2.5,true,false,null,{"a":"b"}],"list":[]})),
            Some(""),
            Some(json!([[1,2],{"x":"y"}])),
        ),
    ] {
        let mut item = json!([{"key":key,"before":before,"after":after},jp]);
        if let Some(detail) = &offer {
            item.as_array_mut().unwrap().push(detail.clone());
        }
        assert_eq!(
            signature(key, before.as_ref(), after.as_ref(), jp, offer.as_ref(),),
            canonical(&item, true),
        );
    }
}
