use std::path::PathBuf;

use serde_json::Value;
use serde_json::json;
use tempfile::TempDir;
use yu_translate::review::serialize;
use yu_translate::review::write;
use yu_translate::tools::Project;
use yu_translate::tools::save;

pub(crate) fn args(words: &str) -> Vec<String> {
    words.split_whitespace().map(str::to_owned).collect()
}

pub(crate) fn put(path: PathBuf, rows: &[Value]) {
    write(&path, Some(&serialize(rows))).unwrap();
}

pub(crate) fn fixture() -> (TempDir, Project) {
    let tmp = tempfile::tempdir().unwrap();
    let p = Project {
        root: tmp.path().into(),
        input: tmp.path().join("translate"),
        reports: tmp.path().join("reports"),
        checks_fallback: Some(
            std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../docs/translate/contracts/checks.md"
            ))
            .unwrap(),
        ),
    };
    save(
        &p.root.join("docs/translate/contracts/glossary.md"),
        "## 词表\n| 日文 | 译法 | 级别 | 说明 |\n| --- | --- | --- | --- |\n| 解錠者 | 解锁者 | 固定 | — |\n",
    )
    .unwrap();
    save(&p.root.join("docs/translate/contracts/terminology.md"), "# 例外").unwrap();
    save(
        &p.root.join("docs/translate/contracts/decisions.md"),
        "# 翻译决策\n\n## 扫描提示词\n\n<!-- yu:table decisions.scan -->\n\n| 类别 | 类型 | 模式 | 提示 |\n| --- | --- | --- | --- |\n| idiom | 字面 | 言葉を失 | 说不出话; 已发现多译法, 需统一 |\n| irony | 正则 | 最低(?!限) | 『真恶劣/人渣』语气; 别译'最差' |\n| kata | 正则 | ペット(?!ボトル｜ショップ｜フード) | 宠物(调教称呼) |\n\n<!-- yu:end -->\n",
    )
    .unwrap();
    let meta = json!({"schema":yu_translate::SCHEMA_V2,"meta":{"counts":{"scenes":2,"text":2},"text_pipeline":{
        "marks":["："],"source_marks":["「"],"mark_sites":{"literal":"「"},"mark_map":{"「":"："},
        "ruby":{"open":"≪","mid":"|","close":"≫"},"ruby_policy":"drop","two_part_separator":"／"}}});
    save(&p.input.join("metadata.json"), &meta.to_string()).unwrap();
    for g in yu_translate::GROUPS {
        for s in ["", ".jp", ".human"] {
            put(p.group(g, s), &[]);
        }
    }
    put(
        p.group("characters", ""),
        &[json!({"key":"speaker","match":"花子","match_translation":"小花"})],
    );
    put(p.group("literals", ""), &[json!({"key":"literal","translation":"："})]);
    for sid in [1, 2] {
        let k = format!("k{sid}");
        put(
            p.scene(sid, ""),
            &[json!({"key":k,"script_id":sid,"pc":42,"line":3,"source":"word","translation":"小花：你好。”"})],
        );
        put(p.scene(sid, ".jp"), &[json!({"key":k,"japanese":"花子「こんにちは」"})]);
        put(p.scene(sid, ".human"), &[json!({"key":k,"human":"小花「您好。」"})]);
    }
    (tmp, p)
}
