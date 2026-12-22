#![allow(clippy::unwrap_used)]

use yu_engine::identity::Identity;
use yu_engine::identity::KERNEL_NAME;

fn sample_identity(engine_version: u32) -> Identity {
    Identity {
        project_name: "euphoria".to_string(),
        game_title: Some("euphoria".to_string()),
        engine_version,
        kernel_version: "2.0.0",
        icon: None,
    }
}

#[test]
fn identity_reports_build_474_version_text_and_summary() {
    let id = sample_identity(474);
    assert_eq!(id.engine_version_text(), "0.474");
    assert!(id.summary().contains("yuris=0.474"));
    assert!(id.window_title().contains("0.474"));
    assert_eq!(id.display_title(), "euphoria");
    assert!(KERNEL_NAME.contains("yuris"));
}
