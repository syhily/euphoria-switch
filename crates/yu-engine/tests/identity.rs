use yu_engine::identity::*;

#[test]
fn supported_range_matches_readme() {
    for version in [0, 255, 276, 292, 450, 466, 481, 486, 495, 500, 555] {
        assert!(
            supported_engine_version(version),
            "{version} should be accepted"
        );
    }
    for version in [1, 100, 200, 254] {
        assert!(
            !supported_engine_version(version),
            "{version} should be rejected"
        );
    }
}
