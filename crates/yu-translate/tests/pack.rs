#![allow(clippy::unwrap_used)]

use std::fs;

use yu_format::json;
use yu_translate::Counts;
use yu_translate::GROUPS;
use yu_translate::SCHEMA_V2;
use yu_translate::pack;

fn fixture(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("yu-translate-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("scenes")).unwrap();
    fs::write(
        dir.join("metadata.json"),
        r#"{"meta":{"text_codec":"cp932"},"schema":"yuris-translate-2"}"#,
    )
    .unwrap();
    for group in GROUPS {
        fs::create_dir_all(dir.join(group)).unwrap();
    }
    fs::write(
        dir.join("characters/characters.jsonl"),
        "{\"key\":\"character:1\",\"match_translation\":\"惠辅\"}\n",
    )
    .unwrap();
    fs::write(
        dir.join("choices/choices.jsonl"),
        "{\"key\":\"choice:1\",\"translation\":\"是\"}\n",
    )
    .unwrap();
    fs::write(
        dir.join("literals/literals.jsonl"),
        "{\"key\":\"literal:1\",\"translation\":\"确认\"}\n",
    )
    .unwrap();
    fs::write(
        dir.join("scenes/s2.jsonl"),
        "{\"key\":\"word:s2:pc1\",\"translation\":\"你好\"}\n",
    )
    .unwrap();
    fs::write(
        dir.join("scenes/s10.jsonl"),
        "{\"key\":\"word:s10:pc1\",\"translation\":\"再见\"}\n",
    )
    .unwrap();

    fs::write(
        dir.join("scenes/s2.jp.jsonl"),
        "{\"key\":\"word:s2:pc1\",\"japanese\":\"こんにちは\"}\n",
    )
    .unwrap();
    fs::write(
        dir.join("scenes/s2.human.jsonl"),
        "{\"key\":\"word:s2:pc1\",\"human\":\"你好\"}\n",
    )
    .unwrap();
    fs::write(dir.join("scenes/notes.txt"), "not a scene\n").unwrap();
    dir
}

#[test]
fn packs_metadata_groups_and_ordered_scenes() {
    let input = fixture("ok");
    let output = input.join("out/translate.json");
    let counts = pack(&input, &output).unwrap();
    assert_eq!(
        counts,
        Counts {
            characters: 1,
            choices: 1,
            literals: 1,
            text: 2,
            scenes: 2
        }
    );
    let packed = fs::read_to_string(&output).unwrap();
    assert!(packed.ends_with('\n'));
    assert_eq!(packed.lines().count(), 1, "the output must be single-line JSON");
    let value = json::parse(&packed).unwrap();
    assert_eq!(value.get("schema").unwrap().as_str(), Some(SCHEMA_V2));
    let text = value.get("text").unwrap().as_array().unwrap();
    assert_eq!(text.len(), 2);

    assert_eq!(
        text.iter()
            .map(|e| e.get("key").unwrap().as_str().unwrap().to_owned())
            .collect::<Vec<_>>(),
        ["word:s2:pc1", "word:s10:pc1"]
    );
    let _ = fs::remove_dir_all(&input);
}

#[test]
fn rejects_duplicate_keys_across_scenes() {
    let input = fixture("dup");
    fs::write(
        input.join("scenes/s11.jsonl"),
        "{\"key\":\"word:s2:pc1\",\"translation\":\"甲\"}\n",
    )
    .unwrap();
    let error = pack(&input, &input.join("out/translate.json")).unwrap_err();
    assert!(error.contains("duplicate key"), "{error}");
    let _ = fs::remove_dir_all(&input);
}

#[test]
fn rejects_missing_scenes_dir() {
    let input = fixture("nosd");
    fs::remove_dir_all(input.join("scenes")).unwrap();
    let error = pack(&input, &input.join("out/translate.json")).unwrap_err();
    assert!(error.contains("scenes"), "{error}");
    let _ = fs::remove_dir_all(&input);
}

#[test]
fn rejects_wrong_schema() {
    let input = fixture("schema");
    fs::write(input.join("metadata.json"), r#"{"schema":"other"}"#).unwrap();
    let error = pack(&input, &input.join("out/translate.json")).unwrap_err();
    assert!(error.contains("schema"), "{error}");
    let _ = fs::remove_dir_all(&input);
}
