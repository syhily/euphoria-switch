#![allow(clippy::unwrap_used)]

mod qa;
mod support;
mod sync;

pub(crate) use support::args;
pub(crate) use support::fixture;
pub(crate) use support::put;

#[test]
fn cli_exit_codes_distinguish_success_violations_and_errors() {
    let bin = env!("CARGO_BIN_EXE_yu-translate");
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("input");
    std::fs::create_dir_all(&input).unwrap();
    for group in yu_translate::GROUPS {
        put(input.join(group).join(format!("{group}.jsonl")), &[]);
    }
    put(
        input.join("scenes/s1.jsonl"),
        &[
            serde_json::json!({"key": "word:s1:pc1", "script_id": 1, "pc": 1, "line": 1, "source": "word", "translation": "你好"}),
        ],
    );

    let run = |args: &[&str]| {
        let mut cmd = std::process::Command::new(bin);
        cmd.args(args).arg("--input").arg(&input).current_dir(tmp.path());
        cmd.output().unwrap()
    };

    assert_eq!(
        std::process::Command::new(bin)
            .arg("--help")
            .output()
            .unwrap()
            .status
            .code(),
        Some(0)
    );
    assert_eq!(run(&["rules", "--bogus"]).status.code(), Some(2));
    assert_eq!(run(&["normalize", "--check"]).status.code(), Some(0));
    assert_eq!(run(&["normalize"]).status.code(), Some(0));

    put(
        input.join("scenes/s1.jsonl"),
        &[
            serde_json::json!({"key": "word:s1:pc1", "script_id": 1, "pc": 1, "line": 1, "source": "word", "translation": "你好ＡＢ"}),
        ],
    );
    assert_eq!(run(&["normalize", "--check"]).status.code(), Some(1));
    assert_eq!(run(&["normalize", "--bogus"]).status.code(), Some(2));
}

#[test]
fn cli_help_flags_cover_top_level_and_all_subcommands() {
    let bin = env!("CARGO_BIN_EXE_yu-translate");
    let tmp = tempfile::tempdir().unwrap();

    for flag in ["--help", "-h"] {
        let out = std::process::Command::new(bin)
            .arg(flag)
            .current_dir(tmp.path())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("yu-translate review"), "missing review in {text}");
        assert!(text.contains("yu-translate <命令> --help"), "{text}");
    }

    let bare = std::process::Command::new(bin)
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert_eq!(bare.status.code(), Some(0));
    assert!(String::from_utf8(bare.stdout).unwrap().contains("用法："));
    assert!(
        !tmp.path().join("target").exists(),
        "bare invocation must not write files"
    );

    for cmd in [
        "review",
        "pack",
        "validate",
        "rules",
        "sync-names",
        "layout",
        "qa",
        "split",
        "merge",
        "normalize",
        "scan",
        "routes",
        "quotes",
    ] {
        for flag in ["--help", "-h"] {
            let out = std::process::Command::new(bin)
                .args([cmd, flag])
                .current_dir(tmp.path())
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(0), "help for {cmd} {flag} failed: {out:?}");
            let text = String::from_utf8(out.stdout).unwrap();
            assert!(
                text.contains(cmd) || (cmd == "pack" && text.contains("yu-translate pack")),
                "unexpected help for {cmd}: {text}"
            );
            assert!(text.contains("--help"), "help text for {cmd} lacks option list: {text}");
        }
    }

    let pack_bin = env!("CARGO_BIN_EXE_pack-translation");
    for flag in ["--help", "-h"] {
        let out = std::process::Command::new(pack_bin)
            .arg(flag)
            .current_dir(tmp.path())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert!(String::from_utf8(out.stdout).unwrap().contains("pack-translation"));
    }
}
