use yu_test_support::evidence;
use yu_test_support::evidence::get;

#[test]
fn fileinfo_relation_vectors_match_the_host_shell_boundary() {
    let sdk = evidence!("p2_system_media_vectors.flat.tsv");
    let game = evidence!("p2_system_media_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        if path.starts_with("fileinfo_relation.") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    assert_eq!(get(&sdk, "fileinfo_relation.shell_association.ret"), "0");
    assert_eq!(
        get(&sdk, "fileinfo_relation.shell_association.value"),
        "\"C:\\\\bin\\\\app.exe\""
    );
    assert_eq!(
        get(&sdk, "fileinfo_relation.shell_association.calls.0.file"),
        "\"save/slot01.sd\""
    );
    assert_eq!(get(&sdk, "fileinfo_relation.no_association.value"), "\"\"");
}
