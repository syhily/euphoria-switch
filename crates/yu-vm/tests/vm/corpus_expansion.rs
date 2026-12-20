use std::collections::BTreeSet;

fn corpus_expansion() -> yu_format::json::Value {
    yu_test_support::evidence_json!("corpus_coverage_expansion.json")
}

fn corpus_audit() -> yu_format::json::Value {
    yu_test_support::evidence_json!("corpus_coverage_audit.json")
}

fn replay_coverage() -> yu_format::json::Value {
    yu_test_support::evidence_json!("corpus_replay_coverage.json")
}

#[test]
fn corpus_expansion_pairs_are_keyword_valid_and_cross_build_identical() {
    let expansion = corpus_expansion();
    let audit = corpus_audit();
    let commands_audit = audit.get("commands").and_then(|v| v.as_object()).expect("commands");
    let pairs = expansion.get("pairs").and_then(|v| v.as_array()).expect("pairs");
    assert_eq!(pairs.len(), 40);

    let mut clean_count = 0usize;
    let mut business_error_count = 0usize;
    let mut seen_pairs = BTreeSet::new();
    for pair in pairs {
        let command = pair.get("command").and_then(|v| v.as_str()).expect("command");
        let kw_set = pair.get("kw_set").and_then(|v| v.as_str()).expect("kw_set");
        assert!(seen_pairs.insert((command.to_string(), kw_set.to_string())));

        let kw_used = commands_audit
            .get(command)
            .and_then(|c| c.get("keywords_used"))
            .and_then(|v| v.as_object())
            .unwrap_or_else(|| panic!("{command} missing from ysc keyword usage table"));
        if kw_set != "(none)" {
            let mut prev: Option<&str> = None;
            for kw in kw_set.split('+') {
                assert!(!kw.is_empty(), "empty keyword in {kw_set}");
                if let Some(p) = prev {
                    assert!(p < kw, "kw_set {kw_set} must be sorted and deduplicated");
                }
                prev = Some(kw);
                assert!(
                    kw_used.contains_key(kw),
                    "keyword {kw} of {command} ({kw_set}) is absent from keywords_used"
                );
            }
        }
        assert_eq!(
            pair.get("kw_set_verified").and_then(|v| v.as_bool()),
            Some(true),
            "{command} {kw_set}"
        );

        let sdk = pair.get("sdk").expect("sdk");
        let game = pair.get("game").expect("game");
        assert_eq!(sdk, game, "SDK/Game mismatch for {command} {kw_set}");
        assert_eq!(
            pair.get("identical_between_builds").and_then(|v| v.as_bool()),
            Some(sdk == game)
        );
        for side in [sdk, game] {
            assert_eq!(side.get("completed").and_then(|v| v.as_bool()), Some(true));
            let errors = side.get("errors").and_then(|v| v.as_array()).expect("errors");
            for field in ["arg_int_sha256", "store_sha256"] {
                let h = side.get(field).and_then(|v| v.as_str()).expect("sha256");
                assert_eq!(h.len(), 64);
                assert!(h.bytes().all(|b| b.is_ascii_hexdigit()));
            }
            let post_pc = side.get("post_pc").and_then(|v| v.as_u64()).expect("post_pc");
            let pc = pair.get("pc").and_then(|v| v.as_u64()).expect("pc");
            assert_ne!(post_pc, pc, "instruction did not advance pc");
            if errors.is_empty() {
                clean_count += 1;
            } else {
                business_error_count += 1;
                assert_eq!(command, "VARACT");
                assert_eq!(errors.len(), 1);
                let code = errors[0].as_array().unwrap()[1].as_u64().expect("error code");
                assert_eq!(code, 108220, "unexpected VARACT error code for {kw_set}");
            }
        }
    }
    assert_eq!(clean_count % 2, 0);
    assert_eq!(business_error_count % 2, 0);
    assert_eq!((clean_count / 2, business_error_count / 2), (37, 3));
}

#[test]
fn corpus_expansion_accounting_matches_replay_baseline_and_audit() {
    let expansion = corpus_expansion();
    let audit = corpus_audit();
    let replay = replay_coverage();

    let baseline = expansion.get("baseline").expect("baseline");
    assert_eq!(
        baseline.get("corpus_pairs").and_then(|v| v.as_u64()),
        replay.get("corpus_pairs").and_then(|v| v.as_u64())
    );
    assert_eq!(
        baseline.get("executed_pairs").and_then(|v| v.as_u64()),
        replay.get("executed_pairs").and_then(|v| v.as_u64())
    );

    let uncovered = replay.get("uncovered").and_then(|v| v.as_array()).expect("uncovered");
    let uncovered_keys: BTreeSet<(String, String)> = uncovered
        .iter()
        .map(|u| {
            (
                u.get("command").and_then(|v| v.as_str()).unwrap().to_string(),
                u.get("kw_set").and_then(|v| v.as_str()).unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(uncovered_keys.len(), uncovered.len());

    let pairs = expansion.get("pairs").and_then(|v| v.as_array()).expect("pairs");
    let mut overlap = 0usize;
    let mut total_pair_occurrences = 0u64;
    for p in pairs {
        let command = p.get("command").and_then(|v| v.as_str()).unwrap().to_string();
        let kw_set = p.get("kw_set").and_then(|v| v.as_str()).unwrap().to_string();
        if uncovered_keys.iter().any(|(c, k)| c == &command && k == &kw_set) {
            overlap += 1;
        }
        let corpus_count = p.get("corpus_count").and_then(|v| v.as_u64()).expect("corpus_count");
        assert!(corpus_count > 0);
        total_pair_occurrences += corpus_count;
        let audit_count = audit
            .get("commands")
            .and_then(|c| c.get(&command))
            .and_then(|c| c.get("count"))
            .and_then(|v| v.as_u64());
        if let Some(ac) = audit_count {
            assert!(corpus_count <= ac, "{command} pair count exceeds command total");
        }
    }
    assert_eq!(overlap, 40);
    assert!(total_pair_occurrences > 0);

    let new_pairs = expansion.get("new_pairs_covered").and_then(|v| v.as_u64()).unwrap();
    let baseline_exec = baseline.get("executed_pairs").and_then(|v| v.as_u64()).unwrap();
    let new_total = expansion
        .get("new_executed_pairs_total")
        .and_then(|v| v.as_u64())
        .unwrap();
    let remaining = expansion.get("remaining_uncovered").and_then(|v| v.as_u64()).unwrap();
    assert_eq!(baseline_exec + new_pairs, new_total);
    assert_eq!(new_total, 249);
    assert_eq!(new_pairs, 37);
    assert_eq!(uncovered.len() as u64 - new_pairs, remaining);
    assert_eq!(remaining, 125);

    let skipped = expansion
        .get("skipped_external_dependency")
        .and_then(|v| v.as_array())
        .expect("skipped_external_dependency");
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].get("command").and_then(|v| v.as_str()), Some("TASKINFO"));
    let skipped_kw = skipped[0].get("kw_set").and_then(|v| v.as_str()).unwrap();
    assert!(uncovered_keys.contains(&("TASKINFO".to_string(), skipped_kw.to_string())));
}
