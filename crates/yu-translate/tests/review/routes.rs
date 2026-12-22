use yu_translate::review::documents::routes::parse_chains;
use yu_translate::review::documents::routes::parse_scope;

#[test]
fn parses_single_scene_scopes_and_ranges() {
    assert_eq!(parse_scope("s190").unwrap(), (190, vec![(0, u32::MAX)]));
    assert_eq!(
        parse_scope("s425:pc2–47、pc109–121").unwrap(),
        (425, vec![(2, 47), (109, 121)])
    );
    assert_eq!(parse_scope("s183:pc232").unwrap(), (183, vec![(232, 232)]));
    assert!(parse_scope("s190–193").is_err());
    assert!(parse_scope("s183:pc2、s184:pc4").is_err());
    assert!(parse_scope("pc10").is_err());
}

#[test]
fn chains_require_contiguous_order_and_disjoint_ranges() {
    let good = "## 人物线连读\n<!-- yu:table scenes.routes_order -->\n\n| 人物线 | 顺序 | 区间 | 衔接与审校说明 |\n| --- | ---: | --- | --- |\n| 测试线 | 1 | s190 | 开场 |\n| 测试线 | 2 | s425:pc2–47、pc109–121 | 后段 |\n\n<!-- yu:end -->\n";
    let lines = parse_chains(good).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].nodes.len(), 2);
    assert!(lines[0].matches(425, 20));
    assert!(!lines[0].matches(425, 60));

    let dup_order = good.replace("| 测试线 | 2 |", "| 测试线 | 1 |");
    assert!(parse_chains(&dup_order).is_err());

    let overlap = good.replace("| s425:pc2–47、pc109–121 |", "| s190 |");
    assert!(parse_chains(&overlap).is_err());
}
