use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};
use yu_translate::terms::*;
const HEADER: &str = "## 测试\n| 日文 | 译法 | 级别 | 说明 |\n| --- | --- | --- | --- |\n";
#[test]
fn changes_are_driven_by_markdown() -> Result<()> {
    for target in ["通关", "过关"] {
        let mut c = Catalog::default();
        c.parse(
            "glossary.md",
            &format!(
                "{HEADER}| クリア | {target} | 固定 | — |\n| オールクリア | 全部通过 | 固定 | — |"
            ),
        )?;
        c.compile(BTreeMap::new())?;
        assert!(c.enforce("word:s1:pc1", "クリアだ。", target).is_ok());
        assert!(c.enforce("word:s1:pc1", "クリアだ。", "通过了").is_err());
        c.enforce("word:s1:pc1", "オールクリア", "全部通过")?;
    }
    Ok(())
}
#[test]
fn rejects_invalid_markdown_and_overrides() {
    for row in [
        "| a | b | 错字 | — |",
        "| a | b | 固定 | — |\n| a | c | 固定 | — |",
        "| a | b |",
        "| a |  | 固定 | — |",
    ] {
        assert!(Catalog::default()
            .parse("glossary.md", &format!("{HEADER}{row}"))
            .is_err());
    }
    let mut c = Catalog::default();
    c.parse(
        "terminology.md",
        "| 范围 | 日文 | 译法 | 理由 |\n| s2:pc1 | 啊 | - | 省略 |",
    )
    .unwrap();
    assert!(c.compile(BTreeMap::new()).is_err());
}

#[test]
fn project_rules_allow_variants_and_protect_exceptions() -> Result<()> {
    let mut c = Catalog::default();
    for name in ["glossary.md", "terminology.md"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/translate/contracts")
            .join(name);
        c.parse(name, &std::fs::read_to_string(path)?)?;
    }
    c.compile(BTreeMap::new())?;
    for (k, j, cn) in [
        ("word:s405:pc15", "クリアだ。", "通关了。"),
        ("word:s259:pc241", "クリアできなくても", "通不了关"),
        ("word:s570:pc381", "照合中……オールクリア", "全部通过"),
        ("word:s1:pc1", "条件をクリア", "满足条件"),
        ("word:s1:pc1", "クリアな色", "透亮"),
        ("word:s416:pc91", "リボン", "布带"),
        ("word:s1:pc1", "", "学生肉棒、拳奸"),
        ("word:s1:pc1", "梨香「叶センパイ」", "梨香：“叶学姐。”"),
        ("word:s1:pc1", "カリカリ", "上火"),
    ] {
        c.enforce(k, j, cn)?;
    }
    for (j, cn) in [
        ("クリアだ。", "通过了。"),
        ("クリアな色", "通关"),
        ("解錠者", "开锁者"),
        ("後輩", "学妹"),
        ("カリカリ", "莉佳"),
        ("リカ", "莉佳"),
        ("合成声「解錠者」", "合成声：“解锁者”"),
        ("白夜センパイ", "白夜学长"),
        ("", "学生肉棒、生肉棒"),
        ("", "拳奸、奸污"),
    ] {
        assert!(c.enforce("word:s1:pc1", j, cn).is_err(), "{j} {cn}");
    }
    assert_eq!(c.groups("クリアボタン"), c.groups("クリアな色"));
    Ok(())
}

#[test]
fn explicit_landing_checks_other_fragment_and_keeps_id() -> Result<()> {
    let mut ids = BTreeSet::new();
    for prefix in ["", "\n\n"] {
        let mut c = Catalog::default();
        c.parse(
            "glossary.md",
            &format!("{HEADER}| 後輩 | 后辈 | 固定 | — |"),
        )?;
        c.parse("terminology.md",&format!("{prefix}| 范围 | 日文 | 译法 | 理由 |\n| s554:pc454 | 後輩 | →pc456:后辈 | 倒装 |\n| s554:pc458 | 後輩 | - | 不再译出 |"))?;
        c.compile(BTreeMap::new())?;
        let source = c.evaluate("word:s554:pc454", "後輩", "这么说");
        ids.insert(source[0].id().to_owned());
        assert_eq!(source[0].verdict, "跨条译出");
        assert_eq!(
            c.evaluate("word:s554:pc458", "後輩", "她")[0].verdict,
            "语境豁免"
        );
        assert!(c.enforce("word:s554:pc456", "だ", "是她。").is_err());
        c.enforce("word:s554:pc456", "だ", "是我的后辈。")?;
    }
    assert_eq!(ids.len(), 1);
    Ok(())
}
