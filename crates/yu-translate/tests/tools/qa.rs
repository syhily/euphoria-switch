use std::collections::BTreeSet;
use std::fs;

use anyhow::Result;
use serde_json::json;
use yu_translate::tools::changes;
use yu_translate::tools::dice;
use yu_translate::tools::merge;
use yu_translate::tools::names;
use yu_translate::tools::normalize;
use yu_translate::tools::qa;
use yu_translate::tools::read;
use yu_translate::tools::save;
use yu_translate::tools::scan;
use yu_translate::tools::split;
use yu_translate::tools::validate;

use crate::args;
use crate::fixture;
use crate::put;

#[test]
fn qa_rejects_empty_rows_and_checks_auxiliary_source_text() -> Result<()> {
    let (_tmp, p) = fixture();
    let original = read(&p.scene(1, ""))?;
    put(p.scene(1, ""), &[json!({"key":"k1","translation":""})]);
    put(p.group("choices", ""), &[json!({"key":"c","translation":"选择"})]);
    put(p.group("choices", ".jp"), &[json!({"key":"c","text":"■"})]);
    assert_eq!(qa::run(&p, args("--strict"))?, 1);
    let dir = p.reports.join("qa");
    assert!(fs::read_to_string(dir.join("empty.tsv"))?.contains("k1"));
    assert!(fs::read_to_string(dir.join("group_block_count.tsv"))?.contains("\tc\t"));
    put(p.scene(1, ""), &original);
    assert_eq!(qa::run(&p, args(""))?, 0);
    assert!(!dir.join("empty.tsv").exists());
    assert!(dir.join("group_block_count.tsv").exists());
    put(p.group("choices", ""), &[]);
    assert_eq!(qa::run(&p, args(""))?, 0);
    assert!(!dir.join("group_block_count.tsv").exists());
    assert!(dir.join("all_issues.tsv").exists());
    Ok(())
}

#[test]
fn sync_names_uses_registered_prefixes_and_checks_before_writing() -> Result<()> {
    let (_tmp, p) = fixture();
    let speaker = json!({"key":"speaker","script_id":121,"pc":5,"match":"花子","name":"花子","match_translation":"花同学","name_translation":"小花"});
    put(p.group("characters", ""), std::slice::from_ref(&speaker));
    put(p.group("characters", ".jp"), &[speaker]);
    let path = p.group("literals", "");
    let site = "literal:s121:pc5:w1:s0";
    put(
        path.clone(),
        &[
            json!({"key":"literal","translation":"「"}),
            json!({"key":site,"translation":"小花"}),
        ],
    );
    put(
        p.group("literals", ".jp"),
        &[json!({"key":"literal","text":"「"}), json!({"key":site,"text":"花子"})],
    );
    let export = p.root.join("export.json");
    save(
        &export,
        &json!({"characters":[{"pc":5,"match":"花子","name":"花子"}]}).to_string(),
    )?;
    assert_eq!(
        names::run(&p, vec!["--export".into(), export.to_string_lossy().into_owned()])?,
        1
    );
    let log = p.root.join("probe.txt");
    save(&log, r#"pc= 5 GOSUB ["es.CHAR.NAME", "花子", "花子"]"#)?;
    let opts = vec!["--registrations".into(), log.to_string_lossy().into_owned()];
    assert_eq!(names::run(&p, opts.clone())?, 1);
    save(&log, r#"pc= 5 GOSUB ["es.CHAR.NAME", "花子", "誤"]"#)?;
    assert!(names::run(&p, opts).is_err());
    assert_eq!(names::run(&p, args("--check"))?, 1);
    let original = read(&p.scene(2, ""))?;
    let mut bad = original.clone();
    bad[0]["translation"] = json!("缺少名签");
    put(p.scene(2, ""), &bad);
    assert!(names::run(&p, args("--apply")).is_err());
    assert_eq!(read(&path)?[1]["translation"], "小花");
    put(p.scene(2, ""), &original);
    assert_eq!(names::run(&p, args("--apply"))?, 0);
    assert_eq!(names::run(&p, vec![])?, 0);
    assert_eq!(read(&path)?[0]["translation"], "：");
    assert_eq!(read(&path)?[1]["translation"], "花同学");
    assert_eq!(read(&p.scene(1, ""))?[0]["translation"], "花同学：你好。”");
    assert_eq!(read(&p.scene(1, ".human"))?[0]["human"], "小花「您好。」");
    Ok(())
}

#[test]
fn check_only_then_normalize_preserves_references_and_coordinates() {
    let (_tmp, p) = fixture();
    let path = p.scene(1, "");
    let mut rows = read(&path).unwrap();
    let jp = fs::read(p.scene(1, ".jp")).unwrap();
    rows[0]["translation"] = json!("中文Ａ1段...。！？");
    put(path.clone(), &rows);
    assert_eq!(normalize::run(&p, vec![]).unwrap(), 1);
    assert_eq!(read(&path).unwrap(), rows);
    normalize::run(&p, args("--apply")).unwrap();
    rows[0]["translation"] = json!("中文 A1 段……？！");
    assert_eq!(read(&path).unwrap(), rows);
    assert_eq!(fs::read(p.scene(1, ".jp")).unwrap(), jp);
    assert_eq!(normalize::run(&p, args("--check")).unwrap(), 0);
    for s in ["　", "··· --- ···", "123...456"] {
        assert_eq!(normalize::format(s, true, true), s);
    }
    assert!(normalize::run(&p, args("--apply --check")).is_err());
}

#[test]
fn split_requires_matching_sources_and_explicit_apply() {
    let (_tmp, p) = fixture();
    let path = p.scene(1, "");
    let before = fs::read(&path).unwrap();
    for suffix in ["", ".jp", ".human"] {
        let mut source = vec![];
        for sid in [1, 2] {
            let mut row = read(&p.scene(sid, suffix)).unwrap().remove(0);
            row["script_id"] = json!(sid);
            if suffix.is_empty() {
                row["translation"] = json!("新译");
            }
            source.push(row);
        }
        put(p.input.join(format!("text{suffix}.jsonl")), &source);
    }
    assert_eq!(split::run(&p, args("--check")).unwrap(), 1);
    assert_eq!(fs::read(&path).unwrap(), before);
    let human = p.input.join("text.human.jsonl");
    let good = read(&human).unwrap();
    put(human.clone(), &good[..1]);
    assert!(split::run(&p, args("--apply")).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    put(human, &good);
    split::run(&p, args("--apply")).unwrap();
    assert_eq!(read(&path).unwrap()[0]["translation"], "新译");
    assert_eq!(split::run(&p, vec![]).unwrap(), 0);
    assert_eq!(split::check(&p).unwrap(), (6, 6));
    put(p.scene(3, ".jp"), &[]);
    assert!(split::check(&p).is_err());
    assert!(split::run(&p, args("--apply")).is_err());
    assert!(p.scene(3, ".jp").exists());
}

#[test]
fn validation_reports_profile_and_count_failures() {
    let (_tmp, p) = fixture();
    assert_eq!(validate::run(&p, args("--strict")).unwrap(), 0);
    put(p.group("literals", ""), &[json!({"key":"literal","translation":"！"})]);
    let mut c = p.all().unwrap();
    c.text.pop();
    c.text[0]["translation"] = json!("小花「≪字|音≫」");
    let report = validate::validate(&p, &c, vec![]).unwrap();
    let rules = report.issues.iter().map(|i| i.rule).collect::<BTreeSet<_>>();
    assert_eq!(
        rules,
        BTreeSet::from(["recognition_mark", "mark_registration", "metadata_count", "ruby_policy"])
    );
}

#[test]
fn decisions_are_validated_as_a_batch_before_writing() {
    let (_tmp, p) = fixture();
    merge::decide(&p, 1, "k1\t小花：早安...\n").unwrap();
    let original = fs::read(p.decisions(1)).unwrap();
    for input in [
        "",
        "k1\t",
        "k1\t甲\nk1\t乙",
        "k2\t错误场景",
        "k1\t你好あ",
        "k1\t坏~",
        "k1\t文本\t错误",
    ] {
        assert!(merge::decide(&p, 1, input).is_err());
        assert_eq!(fs::read(p.decisions(1)).unwrap(), original);
    }
    let old = fs::read(p.scene(1, "")).unwrap();
    put(p.decisions(2), &[json!({"key":"k2","text":""})]);
    assert!(merge::run(&p, args("apply")).is_err());
    assert_eq!(fs::read(p.scene(1, "")).unwrap(), old);
    assert_eq!(merge::run(&p, args("apply 1 --check")).unwrap(), 1);
    assert_eq!(fs::read(p.scene(1, "")).unwrap(), old);
    merge::run(&p, args("apply 1")).unwrap();
    assert_eq!(read(&p.scene(1, "")).unwrap()[0]["translation"], "小花：早安……");
    assert_eq!(merge::run(&p, args("apply 1 --check")).unwrap(), 0);
    assert_eq!(qa::run(&p, args("--strict")).unwrap(), 1);
    let dir = p.reports.join("qa");
    assert_eq!(
        fs::read_to_string(dir.join("duplicate.tsv")).unwrap().lines().count(),
        2
    );
    assert!(
        fs::read_to_string(dir.join("decision_dup.tsv"))
            .unwrap()
            .contains("k1\t小花：早安……\tk2")
    );
}

#[test]
fn progress_replaces_previous_verdict_and_drives_export() {
    let (_tmp, p) = fixture();
    for verdict in ["mt", "mix"] {
        merge::run(&p, args(&format!("progress 1 {verdict} 已复核"))).unwrap();
    }
    assert_eq!(
        fs::read_to_string(p.reports.join("merge/progress.tsv")).unwrap(),
        "1\tmix\t0\t已复核\n"
    );
    merge::run(&p, args("export --todo")).unwrap();
    let dir = p.reports.join("merge/review");
    assert!(!dir.join("s1.txt").exists());
    assert!(
        fs::read_to_string(dir.join("s2.txt"))
            .unwrap()
            .contains("--- k2 line=3 ---\nJP: 花子「こんにちは」\nMT: 小花：你好。”\nHU: 小花「您好。」")
    );
}

#[test]
fn special_scan_filters_exceptions_and_sorts_signals() {
    let (_tmp, p) = fixture();
    put(
        p.scene(1, ".jp"),
        &[json!({"key":"k1","japanese":"最低限のペットボトル"})],
    );
    put(
        p.scene(2, ".jp"),
        &[json!({"key":"k2","japanese":"最低だ、言葉を失った。"})],
    );
    scan::run(&p, args("2 1")).unwrap();
    let candidates = read(&p.reports.join("special/candidates.jsonl")).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["cats"], "idiom+irony");
    assert_eq!(candidates[0]["signal"], "marker");
    assert_eq!(dice("好好好", "好好"), 1.0);
}

#[test]
fn failed_second_write_restores_first_file() {
    let (_tmp, p) = fixture();
    let path = p.scene(1, "");
    let original = fs::read(&path).unwrap();
    assert!(changes(vec![(path.clone(), vec![]), (path.join("impossible"), vec![])]).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn rules_check_and_strict_return_one_for_violations() -> Result<()> {
    let (tmp, mut p) = fixture();
    let staged_input = tmp.path().join("localization/translate");
    std::fs::create_dir_all(staged_input.parent().unwrap()).unwrap();
    std::fs::rename(&p.input, &staged_input).unwrap();
    p.input = staged_input;
    for suffix in ["", ".jp"] {
        let lit = if suffix.is_empty() {
            vec![json!({"key":"literal","translation":"："})]
        } else {
            vec![json!({"key":"literal","text":"："})]
        };
        put(p.group("literals", suffix), &lit);
    }
    for sid in [1, 2] {
        put(
            p.scene(sid, ""),
            &[
                json!({"key":format!("k{sid}"),"script_id":sid,"pc":42,"line":3,"source":"word","translation":"小花：“你好。”"}),
            ],
        );
    }
    let root = tmp.path();
    let git = |args: &[&str]| {
        let st = std::process::Command::new("git")
            .args(["-c", "user.email=test@example.invalid", "-c", "user.name=Test"])
            .args(args)
            .current_dir(root)
            .status()
            .unwrap();
        assert!(st.success(), "git {args:?} failed");
    };
    git(&["init", "-q"]);
    git(&["add", "docs", "localization/translate"]);
    git(&["commit", "-q", "-m", "fixture"]);

    assert_eq!(yu_translate::tools::gate::run(&p, args("--check"))?, 0);
    assert_eq!(yu_translate::tools::gate::run(&p, args("--check --strict"))?, 0);

    let mut jp = read(&p.scene(1, ".jp"))?;
    jp[0]["japanese"] = json!("花子「解錠者よ」");
    put(p.scene(1, ".jp"), &jp);
    let mut row = read(&p.scene(1, ""))?;
    row[0]["translation"] = json!("小花：“解錠者。”");
    put(p.scene(1, ""), &row);
    assert_eq!(yu_translate::tools::gate::run(&p, args("--check"))?, 1);
    assert_eq!(yu_translate::tools::gate::run(&p, args("--check --strict"))?, 1);

    row[0]["translation"] = json!("小花：“你好，解锁者。”");
    put(p.scene(1, ""), &row);
    assert_eq!(yu_translate::tools::gate::run(&p, args("--check"))?, 0);
    assert_eq!(yu_translate::tools::gate::run(&p, args("--check --strict"))?, 0);

    save(
        &root.join("docs/translate/contracts/glossary.md"),
        "## 词表\n| 日文 | 译法 | 级别 | 说明 |\n| --- | --- | --- | --- |\n",
    )?;
    assert_eq!(yu_translate::tools::gate::run(&p, args("--check"))?, 0);
    assert_eq!(yu_translate::tools::gate::run(&p, args("--check --strict"))?, 1);
    Ok(())
}
