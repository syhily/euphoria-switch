use std::fs;

use serde_json::json;
use yu_translate::review::documents::Index;
use yu_translate::tools::Project;
use yu_translate::tools::quotes;
use yu_translate::tools::read;
use yu_translate::tools::routes;
use yu_translate::tools::save;

use crate::support::args;
use crate::support::fixture;
use crate::support::put;

fn full_scenes_md(extra_table: &str) -> String {
    format!(
        "# 场景精校地图\n\n## 路线\n<!-- yu:table scenes.routes -->\n\n| 路线 | 场号范围 |\n| --- | --- |\n| 共通 | 1–2 |\n\n<!-- yu:end -->\n\n## 剧情阶段\n<!-- yu:table scenes.stages -->\n\n| 阶段 | 场号范围 | 剧情 | 对读重点 |\n| --- | --- | --- | --- |\n| 测试阶段 | 1–2 | 事件 | 要点 |\n\n<!-- yu:end -->\n\n## 分段索引\n\n### seg01\n\n<!-- yu:table scenes.index.seg01 -->\n\n| 场景 | H 行 | 主要说话人 | 样例 key |\n| --- | ---: | --- | --- |\n| s1 | 0 | 惠辅 | `word:s1:pc10` |\n| s2 | 0 | 惠辅 | `word:s2:pc10` |\n\n<!-- yu:end -->\n\n## 人物线连读\n{extra_table}\n"
    )
}

fn write_scenes_md(p: &Project, body: &str) -> anyhow::Result<()> {
    save(
        &p.root.join("docs/translate/contracts/scenes.md"),
        &format!("# 场景精校地图\n{body}\n"),
    )
}

fn setup_routes_fixture() -> anyhow::Result<(tempfile::TempDir, Project)> {
    let (tmp, p) = fixture();
    for (sid, lines) in [
        (1, vec!["首句旧译", "中间台词", "末句现译"]),
        (2, vec!["第二场首句", "第二场末句"]),
    ] {
        let mut cur = Vec::new();
        let mut jp = Vec::new();
        for (i, text) in lines.iter().enumerate() {
            let pc = (i + 1) * 10;
            cur.push(json!({"key": format!("word:s{sid}:pc{pc}"), "script_id": sid, "pc": pc, "line": i + 1, "source": "word", "translation": text}));
            jp.push(json!({"key": format!("word:s{sid}:pc{pc}"), "script_id": sid, "pc": pc, "line": i + 1, "japanese": format!("セリフ{sid}-{pc}")}));
        }
        put(p.scene(sid, ""), &cur);
        put(p.scene(sid, ".jp"), &jp);
    }
    let table = "<!-- yu:table scenes.routes_order -->\n| 人物线 | 顺序 | 区间 | 衔接与审校说明 |\n| --- | --- | --- | --- |\n| 合欢线 | 1 | s1:pc10–pc20 | 后接 `s99` 跳走；本节点区间（首句 `word:s1:pc10`「旧首句」，末句 `word:s1:pc20`「旧末句」） |\n| 合欢线 | 2 | s2 | 本节点区间（首句 `word:s2:pc10`「旧场首句」，末句 `word:s2:pc20`「旧场末句」） |\n\n<!-- yu:end -->";
    let body = &full_scenes_md(table);
    write_scenes_md(&p, body)?;
    Ok((tmp, p))
}

#[test]
fn routes_fixes_stale_note_quotes_and_reports_hints() -> anyhow::Result<()> {
    let (_tmp, p) = setup_routes_fixture()?;
    assert_eq!(routes::run(&p, args("--fix-note-quotes"))?, 0);
    let after = fs::read_to_string(p.root.join("docs/translate/contracts/scenes.md"))?;
    assert!(after.contains("| 合欢线 | 1 | s1:pc10–pc20 | 后接 `s99` 跳走；本节点区间（首句 `word:s1:pc10`「首句旧译」，末句 `word:s1:pc20`「中间台词」） |"), "{after}");
    assert!(
        after.contains("本节点区间（首句 `word:s2:pc10`「第二场首句」，末句 `word:s2:pc20`「第二场末句」）"),
        "{after}"
    );
    let index = Index::load_partial(&p.root, "");
    assert!(index.is_err());
    assert_eq!(routes::run(&p, args("--check-notes"))?, 0);
    assert_eq!(routes::run(&p, args("--fix-note-quotes"))?, 0);
    Ok(())
}

#[test]
fn quotes_check_and_write_marked_blocks() -> anyhow::Result<()> {
    let (_tmp, p) = fixture();
    for sid in [1u32, 2] {
        put(
            p.scene(sid, ""),
            &[
                json!({"key":format!("word:s{sid}:pc42"),"script_id":sid,"pc":42,"line":1,"source":"word","translation":format!("小花：“你好，第{sid}场。”")}),
            ],
        );
        put(
            p.scene(sid, ".jp"),
            &[json!({"key":format!("word:s{sid}:pc42"),"script_id":sid,"pc":42,"text":format!("セリフ{sid}")})],
        );
    }
    write_scenes_md(
        &p,
        &full_scenes_md(
            "<!-- yu:table scenes.routes_order -->\n| 人物线 | 顺序 | 区间 | 衔接与审校说明 |\n| --- | --- | --- | --- |\n| 合欢线 | 1 | s1 | 整场 |\n\n<!-- yu:end -->",
        ),
    )?;
    fs::write(
        p.root.join("docs/translate/free.md"),
        "# 引用测试\n\n示例：<!-- yu:q s1:pc42 -->「旧台词」<!-- /yu:q --> 与 <!-- yu:q s1:pc42–pc42 -->旧裸文本<!-- /yu:q -->。\n",
    )?;
    assert_eq!(quotes::run(&p, args(""))?, 1);
    assert_eq!(quotes::run(&p, args("--write"))?, 0);
    let after = fs::read_to_string(p.root.join("docs/translate/free.md"))?;
    let expected = read(&p.scene(1, ""))?[0]["translation"].as_str().unwrap().to_owned();
    assert!(
        after.contains(&format!("<!-- yu:q s1:pc42 -->「{expected}」<!-- /yu:q -->")),
        "{after}"
    );
    assert!(
        after.contains(&format!("<!-- yu:q s1:pc42–pc42 -->{expected}<!-- /yu:q -->")),
        "{after}"
    );
    assert_eq!(quotes::run(&p, args("--check"))?, 0);
    fs::write(
        p.root.join("docs/translate/code-block.md"),
        "# 示例\n\n```markdown\n<!-- yu:q sX:pcY -->占位<!-- /yu:q -->\n```\n",
    )?;
    assert_eq!(quotes::run(&p, args("--check"))?, 0);
    Ok(())
}

#[test]
fn qa_reports_unused_variants_without_flagging_spaced_hits() -> anyhow::Result<()> {
    let (_tmp, p) = fixture();
    save(
        &p.root.join("docs/translate/contracts/glossary.md"),
        "## 词表\n| 日文 | 译法 | 级别 | 说明 |\n| --- | --- | --- | --- |\n| 解錠者 | 解锁者／开锁人 | 复核 | — |\n| マンカス | 阴垢／垢物 | 复核 | — |\n",
    )?;
    put(
        p.scene(1, ""),
        &[
            json!({"key":"word:s1:pc10","script_id":1,"pc":10,"line":1,"source":"word","translation":"解錠者"}),
            json!({"key":"word:s1:pc20","script_id":1,"pc":20,"line":2,"source":"word","translation":"解錠者"}),
        ],
    );
    write_scenes_md(
        &p,
        &full_scenes_md(
            "<!-- yu:table scenes.routes_order -->\n| 人物线 | 顺序 | 区间 | 衔接与审校说明 |\n| --- | --- | --- | --- |\n| 合欢线 | 1 | s1 | 整场 |\n\n<!-- yu:end -->",
        ),
    )?;
    put(
        p.scene(1, ".jp"),
        &[
            json!({"key":"word:s1:pc10","japanese":"解錠者とマンカス"}),
            json!({"key":"word:s1:pc20","japanese":"解錠者とマンカス"}),
        ],
    );
    put(
        p.scene(2, ""),
        &[json!({"key":"word:s2:pc10","script_id":2,"pc":10,"line":1,"source":"word","translation":"マンカス垢物"})],
    );
    put(
        p.scene(2, ".jp"),
        &[json!({"key":"word:s2:pc10","japanese":"解錠者とマンカス"})],
    );
    assert_eq!(yu_translate::tools::qa::run(&p, args(""))?, 0);
    let tsv = fs::read_to_string(p.reports.join("qa/term_variants.tsv"))?;
    assert!(
        tsv.contains("解錠者\t复核\t开锁人\t3\tglossary.md:L4\tword:s1:pc10"),
        "{tsv}"
    );
    assert!(!tsv.contains("垢物"), "垢物 is used once, must not be zero-hit: {tsv}");
    Ok(())
}
