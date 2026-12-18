use yu_format::json::parse;

#[test]
fn corpus_replay_coverage_report_matches_recorded_counts() {
    let report = parse(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reverse/evidence/corpus_replay_coverage.json"
    )))
    .expect("corpus replay coverage JSON");
    assert_eq!(
        report.get("corpus_pairs").and_then(|value| value.as_u64()),
        Some(374)
    );
    assert_eq!(
        report
            .get("executed_pairs")
            .and_then(|value| value.as_u64()),
        Some(212)
    );
    assert_eq!(
        report
            .get("unmapped_events")
            .and_then(|value| value.as_u64()),
        Some(0)
    );
    assert_eq!(
        report
            .get("name_mismatches")
            .and_then(|value| value.as_u64()),
        Some(0)
    );
    let files = report
        .get("coverage_files")
        .and_then(|value| value.as_array())
        .expect("coverage_files");
    assert_eq!(files.len(), 18);
    assert!(files
        .iter()
        .filter_map(|value| value.as_str())
        .all(|name| !name.contains('/')));
    let harness = report
        .get("harness_files")
        .and_then(|value| value.as_array())
        .expect("harness_files");
    assert!(harness.len() >= 50);
    assert!(harness
        .iter()
        .filter_map(|value| value.as_str())
        .all(|name| !name.contains('/')));
    let uncovered = report
        .get("uncovered")
        .and_then(|value| value.as_array())
        .expect("uncovered");
    assert_eq!(uncovered.len(), 162);
    assert_eq!(
        report
            .get("uncovered_in_loaded_scripts")
            .and_then(|value| value.as_u64()),
        Some(154)
    );
    assert_eq!(
        report
            .get("uncovered_in_unloaded_scripts")
            .and_then(|value| value.as_u64()),
        Some(8)
    );
    let top = &uncovered[0];
    assert_eq!(
        top.get("command").and_then(|value| value.as_str()),
        Some("GOSUB")
    );
    assert_eq!(
        top.get("corpus_count").and_then(|value| value.as_u64()),
        Some(1200)
    );
    let classes = report
        .get("uncovered_classes")
        .and_then(|value| value.as_object())
        .expect("uncovered_classes");
    assert_eq!(
        classes.get("suite").and_then(|value| value.as_u64()),
        Some(92)
    );
    assert_eq!(
        classes.get("suite-atoms").and_then(|value| value.as_u64()),
        Some(70)
    );
    assert_eq!(
        classes.get("documented").and_then(|value| value.as_u64()),
        None
    );
    assert_eq!(
        classes.get("unexercised").and_then(|value| value.as_u64()),
        None
    );
    let documented = parse(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reverse/evidence/corpus_unreachable.json"
    )))
    .expect("corpus unreachable reasons")
    .as_object()
    .expect("reason map")
    .clone();
    let classified = report
        .get("uncovered_classified")
        .and_then(|value| value.as_array())
        .expect("uncovered_classified");
    assert_eq!(classified.len(), 162);
    let mut suite = 0;
    let mut atoms = 0;
    let mut reasons = 0;
    for entry in classified {
        let command = entry
            .get("command")
            .and_then(|value| value.as_str())
            .unwrap();
        let kw_set = entry
            .get("kw_set")
            .and_then(|value| value.as_str())
            .unwrap();
        match entry.get("class").and_then(|value| value.as_str()) {
            Some("suite") => {
                suite += 1;
                let suites = entry
                    .get("suites")
                    .and_then(|value| value.as_array())
                    .unwrap();
                assert!(!suites.is_empty(), "{command} {kw_set}");
            }
            Some("suite-atoms") => atoms += 1,
            Some("documented") => {
                reasons += 1;
                let key = format!("{command} {kw_set}");
                let reason = entry
                    .get("reason")
                    .and_then(|value| value.as_str())
                    .unwrap();
                assert_eq!(
                    documented.get(&key).and_then(|value| value.as_str()),
                    Some(reason),
                    "{key}"
                );
                assert!(reason.starts_with("not executed: "), "{key}");
            }
            other => panic!("unclassified uncovered pair {command} {kw_set}: {other:?}"),
        }
    }
    assert_eq!((suite, atoms, reasons), (92, 70, 0));
    assert_eq!(documented.len(), 0);
}
