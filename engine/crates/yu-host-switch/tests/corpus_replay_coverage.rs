use yu_format::json::parse;

#[test]
fn corpus_replay_coverage_report_matches_recorded_counts() {
    let report = parse(include_str!(
        "../../../../reverse/evidence/corpus_replay_coverage.json"
    ))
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
}
