use yu_gfx::layer::{EngineValue, SizeU32};
use yu_gfx::op::ImageAction;
use yu_gfx::state::*;
use yu_test_support::evidence;
use yu_test_support::evidence::{children, get, int, ints};
#[test]
fn paint_flag_matches_0474_rectpaint_vectors() {
    let evidence = evidence!("rectpaint_flag_vectors.flat.tsv");
    let action = |name: &str| match name {
        "RECTPAINT" => ImageAction::RectPaint,
        "RECTPAINT2" => ImageAction::RectPaint2,
        "RECTPAINT3" => ImageAction::RectPaint3,
        other => panic!("unknown action {other}"),
    };
    let mut checked = 0;
    for i in children(&evidence, "cases") {
        let case = format!("cases.{i}");
        let name = get(&evidence, &format!("{case}.action")).trim_matches('"');
        let set = int(get(&evidence, &format!("{case}.set")));
        let region = ints(get(&evidence, &format!("{case}.region")));
        let initial = int(get(&evidence, &format!("{case}.initial_flag"))) == 1;
        let flag = int(get(&evidence, &format!("{case}.flag"))) == 1;
        let whole = region.iter().all(|v| *v < 0);
        let got = paint_flag(&action(name), Some(&EngineValue::Int(set)), whole);
        match got {
            Some(value) => assert_eq!(value, flag, "{case}: {name} set={set}"),
            None => assert_eq!(initial, flag, "{case}: {name} must leave the flag alone"),
        }
        checked += 1;
    }
    assert_eq!(checked, 14);
}

#[test]
fn rectpaint_flag_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("rectpaint_flag_vectors.flat.tsv");
    let game = evidence!("rectpaint_flag_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("rectpaint_flag_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "1");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&check, "code.rectpaint.generated"),
        get(&diff, "twins.rectpaint")
    );
}

#[test]
fn boundary_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("render_boundary_vectors.flat.tsv");
    let game = evidence!("render_boundary_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("render_boundary_vectors_game_diff.flat.tsv");
    let mut identical = 0;
    for (path, value) in &diff {
        if path.ends_with(".identical") {
            assert_eq!(value, "true", "{path}");
            identical += 1;
        }
    }
    assert_eq!(identical, 21);
    assert_eq!(get(&diff, "identical_cases"), "21");
}

#[test]
fn paint_flag_boundary_regions_match_0474_vectors() {
    let evidence = evidence!("render_boundary_vectors.flat.tsv");
    let size = Some(SizeU32 {
        width: 4,
        height: 4,
    });
    for key in [
        "rectpaint52_2_2_9_9_set020304",
        "rectpaint52_-1_-1_2_2_set020304",
        "rectpaint53_2_2_9_9_set000080",
        "rectpaint53_2_2_1_1_set000080",
        "rectpaint54_-1_-1_2_2_set020304",
        "rectpaint53_0_0_3_3_set0000ff",
    ] {
        let fields: Vec<&str> = key.split('_').collect();
        let action = match fields[0] {
            "rectpaint52" => ImageAction::RectPaint,
            "rectpaint53" => ImageAction::RectPaint2,
            "rectpaint54" => ImageAction::RectPaint3,
            other => panic!("{other}"),
        };
        let region: Vec<i64> = fields[1..5].iter().map(|v| v.parse().unwrap()).collect();
        let set = i64::from_str_radix(fields[5].trim_start_matches("set"), 16).unwrap();
        let changed = ints(get(&evidence, &format!("{key}.changed")));
        if region[2] < region[0] || region[3] < region[1] {
            assert!(
                changed.is_empty(),
                "{key}: a reversed region writes nothing"
            );
        }
        let whole = region_covers_whole(
            size,
            Some(region[0] as f64),
            Some(region[1] as f64),
            Some(region[2] as f64),
            Some(region[3] as f64),
        );
        let flag = paint_flag(&action, Some(&EngineValue::Int(set)), whole);
        let recorded = int(get(&evidence, &format!("{key}.flag")));
        match flag {
            Some(value) => assert_eq!(value, recorded == 1, "{key}"),
            None => assert_eq!(recorded, 0, "{key}: RECTPAINT leaves the flag alone"),
        }
    }
    assert!(region_covers_whole(size, None, None, None, None));
    assert!(!region_covers_whole(
        size,
        Some(0.0),
        Some(0.0),
        Some(2.0),
        Some(3.0)
    ));
    assert!(!region_covers_whole(
        size,
        Some(0.0),
        Some(0.0),
        Some(3.0),
        Some(2.0)
    ));
    assert!(region_covers_whole(
        size,
        Some(-9.0),
        Some(-9.0),
        Some(99.0),
        Some(99.0)
    ));
    assert!(region_covers_whole(None, None, None, None, None));
    assert!(!region_covers_whole(None, Some(0.0), None, None, None));
}
