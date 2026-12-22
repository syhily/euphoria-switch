#![allow(clippy::unwrap_used)]

use yu_sound::mixer::pan_hundredths_db;
use yu_test_support::evidence;
use yu_test_support::evidence::get;

#[test]
fn pan_out_of_range_resets_to_center_per_0474() {
    let evidence = evidence!("p2_system_media_vectors.flat.tsv");
    let mut checked = 0;
    for (path, _) in &evidence {
        let Some(rest) = path.strip_prefix("sound_and_movie_volume_pan.pan_db_hundredths.") else {
            continue;
        };
        let pan: i64 = rest.parse().expect("pan value");
        let want: i64 = get(&evidence, path).parse().expect("dB hundredths");
        assert_eq!(pan_hundredths_db(pan), want, "PAN={pan}");
        checked += 1;
    }
    assert_eq!(checked, 9);
}

#[test]
fn system_media_vectors_are_identical_on_the_game_build() {
    let sdk = evidence!("p2_system_media_vectors.flat.tsv");
    let game = evidence!("p2_system_media_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p2_system_media_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "9");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, cmd) in [
        ("system", "23"),
        ("systeminfo", "35"),
        ("mouse", "55"),
        ("movie", "58"),
        ("task", "79"),
        ("ymv", "93"),
        ("fileinfo", "16"),
        ("system_display", "76"),
        ("task_cmd", "77"),
    ] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("handlers.{cmd}.game"))
        );
    }
    for twin in ["sound_volume", "movie_volume", "sound_pan", "path_resolver"] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("paired.{twin}.game"))
        );
    }
    assert_eq!(get(&diff, "twins.vfs_lookup"), get(&check, "derived.vfs_lookup.game"));
}
