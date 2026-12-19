use std::collections::BTreeMap;
use std::fs;

use anyhow::Result;
use serde_json::json;
use yu_translate::review::SCENES;
use yu_translate::review::git;
use yu_translate::review::model::parse_rows;
use yu_translate::review::storage::serialize;

use crate::FILE;
use crate::Fixture;
use crate::load_index;
use crate::public;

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
    fs::write(
        dir.join("scenes.md"),
        "## 剧情阶段\n| 阶段 | 场号范围 | 剧情 | 对读重点 |\n| 大场 | 1–5、7 | 过场 | 回顾 |\n| 支线 | 1–2 | 改称 | 先称姓 |\n## 关键场景\n| 场景 | 类型 | 事件 | 审校要点 |\n| s1 | H | 甲 · 问答 | pc1、3 放慢，接 s2:pc4 |\n| s2–3 | 情感 | 争执 | 接 s1 |\n",
    )?;
    fs::write(dir.join("h-scene-review.md"), "## 甲与乙\n| s1 → s3 | 先急后缓 |\n")?;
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
    assert!(
        !docs
            .references("word:s2:pc3")
            .iter()
            .any(|i: &String| i == "voice-decisions.md:L3")
    );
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
    assert!(!cards(2).iter().any(|c| c["kind"] == "focus" || c["kind"] == "voice"));
    Ok(())
}

#[test]
fn voice_profiles_follow_speakers_fragments_and_explicit_cases() -> Result<()> {
    let f = Fixture::new()?;
    let docs = f.root().join("docs/translate/contracts");
    let profiles = "## 主要角色\n| 角色 | 身份 | 常用口吻 | 情绪与阶段变化 | 关联名签 |\n| 叶 | 同学 | 轻声 | 急切 | 小叶 |\n| 梨香 | 后辈 | 试探 | 迟疑 | 莉佳、リカ |\n";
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
    assert!(
        review
            .docs
            .references("word:s1:pc2")
            .contains(&"voice-decisions.md:L3".into())
    );
    fs::write(docs.join("voice-decisions.md"), table.replace("## 叶", "## 未知"))?;
    assert!(load_index(f.root()).is_err());
    fs::write(docs.join("voice-decisions.md"), table.replace("pc1–3", "pc99"))?;
    let index = load_index(f.root())?;
    assert!(
        index
            .check_voices(&Default::default())
            .unwrap_err()
            .to_string()
            .contains("pc99")
    );
    Ok(())
}

#[test]
fn links_sources_and_preserves_scope_and_ambiguous_terms() -> Result<()> {
    let f = Fixture::new()?;
    let dir = f.root().join("docs/translate/contracts");
    fs::write(dir.join("scenes.md"), "## 路线\n| 路线 | 场号范围 |\n| 支线 | 1–3 |\n")?;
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
    assert!(scene["entries"].as_array().unwrap().iter().any(|e| {
        e["pc"] == 2
            && e["constraints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["expected"] == "单间")
    }));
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
    fs::write(
        &path,
        format!(
            "{md}\n## 逐句关联\n| 核对方式 | 事件 | 对应 key | 取舍依据 |\n| --- | --- | --- | --- |\n| 逐字 | 回放 | `word:s1:pc1`、`word:s1:pc3` | 同句 |\n| 对读 | 称呼 | `word:s1:pc3`、`word:s1:pc4` | 允许变体 |\n"
        ),
    )?;
    let r = f.review()?;
    let p = public(&r);
    assert_eq!(p["scenes"][0]["sampleKey"], "word:s1:pc3");
    assert_eq!(p["scenes"][0]["sample"], "未变更");
    assert_eq!(p["sceneLinks"].as_array().unwrap().len(), 2);
    assert_eq!(r.docs.mismatches(&r.scenes["s1"].work).len(), 1);
    assert!(
        r.check_replays(&serde_json::from_value(json!({"s1":{"word:s1:pc1":"new"}}))?)
            .is_err()
    );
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
