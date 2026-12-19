use yu_test_support::evidence;
use yu_test_support::evidence::get;

#[test]
fn p3_cg_vectors_are_identical_on_the_game_build() {
    let sdk = evidence!("p3_cg_vectors.flat.tsv");
    let game = evidence!("p3_cg_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p3_cg_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "6");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.cg"),
        get(&check, "compositor_code.CG_HANDLER.generated")
    );
    assert_eq!(get(&diff, "twins.lookup"), get(&check, "code.lookup.generated"));
}
