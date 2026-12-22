use yu_translate::review::documents::Index;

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
    assert!(inventory(&format!("{b}\n{a}")).compare(&original).is_empty());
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

#[test]
fn route_rows_diff_per_line_and_step() {
    let inventory = |notes: &[&str]| {
        let mut index = Index::default();
        let rows: String = notes
            .iter()
            .enumerate()
            .map(|(i, note)| format!("| 合欢线 | {} | s190 | {} |\n", i + 1, note))
            .collect();
        index.sources.insert(
            "docs/translate/contracts/scenes.md".into(),
            format!("## 人物线连读\n| 人物线 | 顺序 | 区间 | 衔接与审校说明 |\n| --- | --- | --- | --- |\n{rows}"),
        );
        index.inventory()
    };
    let base = inventory(&["第一段说明", "第二段说明"]);
    let after = inventory(&["第一段说明", "改后的第二段说明"]);
    assert!(base != after);
    assert!(after.compare(&base).is_empty());
    let removed_second = inventory(&["第一段说明"]);
    let risks = removed_second.compare(&base);
    assert_eq!(risks.len(), 1, "{risks:?}");
    assert!(risks[0].starts_with("删除 人物线 合欢线 #2："), "{risks:?}");
    assert!(!risks[0].contains("第一段说明"), "{risks:?}");
}
