use yu_translate::review::documents::*;
#[test]
fn compare_tracks_deletion_downgrade_and_new_exemption() {
    let inventory = |rows: &str| {
        let mut index = Index::default();
        index.sources.insert(
            "docs/translate/contracts/glossary.md".into(),
            format!("| 日文 | 译法 | 级别 | 说明 |\n| --- | --- | --- | --- |\n{rows}"),
        );
        index.inventory()
    };
    let a = "| クリア | 通关 | 固定 | — |";
    let b = "| 後輩 | 后辈 | 复核 | — |";
    let original = inventory(&format!("{a}\n{b}"));
    assert!(inventory(&format!("{b}\n{a}"))
        .compare(&original)
        .is_empty());
    assert_eq!(inventory(b).compare(&original).len(), 1);
    assert_eq!(
        inventory(&format!("{a}\n{b}").replace("固定", "参考"))
            .compare(&original)
            .len(),
        1
    );
    assert_eq!(
        inventory(&format!(
            "{a}\n{b}\n\n| 范围 | 日文 | 译法 | 理由 |\n| s1:pc2 | 後輩 | - | 省略 |"
        ))
        .compare(&original)
        .len(),
        1
    );
}
