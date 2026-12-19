use yu_test_support::evidence;

#[test]
fn mouse_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("p2_mouse_vectors.flat.tsv");
    let game = evidence!("p2_mouse_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p2_mouse_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "6");
    assert_eq!(get(&diff, "twins.mouse"), "\"0x4440a4\"");
    assert_eq!(get(&diff, "twins.frame_loop"), "\"0x41260a\"");
    assert_eq!(get(&diff, "twins.show_cursor"), "\"0x439310\"");
    assert_eq!(get(&diff, "twins.cursor_builder"), "\"0x4446d0\"");
}
