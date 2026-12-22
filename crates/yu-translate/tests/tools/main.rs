mod qa;
mod support;
mod sync;

pub(crate) use support::*;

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
