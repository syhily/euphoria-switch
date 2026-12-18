use yu_test_support::evidence;
use yu_test_support::evidence::get;

#[test]
fn system_screen_vectors_match_the_screen_contract() {
    let sdk = evidence!("p2_system_media_vectors.flat.tsv");
    let game = evidence!("p2_system_media_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        if path.starts_with("system_screen.") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    for key in [
        "screen_x_044c",
        "window_x_06ec",
        "client_x_0444",
        "backbuffer_x_0454",
    ] {
        assert_eq!(
            get(&sdk, &format!("system_screen.set_1280x720.{key}")),
            "1280"
        );
    }
    for key in [
        "screen_y_0450",
        "window_y_06ec",
        "client_y_0448",
        "backbuffer_y_0458",
    ] {
        assert_eq!(
            get(&sdk, &format!("system_screen.set_1280x720.{key}")),
            "720"
        );
    }
    assert_eq!(get(&sdk, "system_screen.set_1280x720.ret"), "0");
    assert_eq!(
        get(&sdk, "system_screen.nonpositive_ignored.screen_x_044c"),
        "1280"
    );
    assert_eq!(
        get(&sdk, "system_screen.nonpositive_ignored.screen_y_0450"),
        "720"
    );
}
