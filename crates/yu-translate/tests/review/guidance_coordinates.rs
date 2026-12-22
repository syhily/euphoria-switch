use std::fs;

use anyhow::Result;
use yu_translate::review::SCENES;
use yu_translate::review::documents::CONTRACTS;
use yu_translate::review::documents::Index;
use yu_translate::review::storage::serialize;

use crate::support::checks_contract;

fn refs_for(line: &str, heading: &str) -> Result<(tempfile::TempDir, Index)> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let contracts = root.join(CONTRACTS);
    fs::create_dir_all(&contracts)?;
    fs::write(contracts.join("decisions.md"), format!("{heading}\n\n{line}\n"))?;
    fs::create_dir_all(root.join(SCENES))?;
    fs::write(
        root.join(SCENES).join("s1.jsonl"),
        serialize(&[serde_json::json!({"key":"word:s1:pc1","translation":"占位"})]),
    )?;
    let idx = Index::load_partial(root, &checks_contract())?;
    Ok((dir, idx))
}

fn has_ref(idx: &Index, key: &str, line_no: usize) -> bool {
    let id = format!("decisions.md:L{line_no}");
    idx.references(key).contains(&id)
}

#[test]
fn backticks_do_not_suppress_coordinates() -> Result<()> {
    let (_dir, idx) = refs_for("接 `s446:pc150` 与 `pc155`", "## 标点")?;
    assert!(has_ref(&idx, "word:s446:pc150", 3) && has_ref(&idx, "word:s446:pc155", 3));
    Ok(())
}

#[test]
fn bare_s_mid_sentence_steals_current_cur_but_not_next_sentence() -> Result<()> {
    let (_dir, idx) = refs_for("通 s472 时 pc155 两项。下句 pc87 仍回主场。", "## s446")?;
    assert!(has_ref(&idx, "word:s472:pc155", 3));
    assert!(has_ref(&idx, "word:s446:pc87", 3));
    assert!(!has_ref(&idx, "word:s472:pc87", 3));
    Ok(())
}

#[test]
fn sentence_initial_s_sets_persistent_owner_across_sentences() -> Result<()> {
    let (_dir, idx) = refs_for("s349:pc16 莳羽走开。pc62 惠辅答", "## s350")?;
    assert!(has_ref(&idx, "word:s349:pc62", 3));
    assert!(!has_ref(&idx, "word:s350:pc62", 3));
    Ok(())
}

#[test]
fn bare_owner_update_requires_clean_prefix() -> Result<()> {
    let (_dir, idx) = refs_for("梨香从恳求到失控（pc63–65 接独占感）", "## 无编号")?;
    assert!(!has_ref(&idx, "word:s10:pc63", 3));
    assert!(!has_ref(&idx, "word:s63:pc63", 3));

    let (_dir2, idx2) = refs_for("s447、448 之后 pc5，区间 s403–419 后 pc7", "## s10")?;
    assert!(has_ref(&idx2, "word:s448:pc5", 3));
    assert!(has_ref(&idx2, "s419", 3));
    assert!(!has_ref(&idx2, "word:s419:pc7", 3));
    Ok(())
}

#[test]
fn scene_list_owner_is_first_or_last_depending_on_context() -> Result<()> {
    let (_dir, idx) = refs_for("s403–419 区间后 pc7", "## 列表")?;
    for sid in 403..=419 {
        assert!(
            has_ref(&idx, &format!("s{sid}"), 3),
            "expected scene s{sid} to be referenced"
        );
        assert!(!has_ref(&idx, &format!("word:s{sid}:pc7"), 3));
    }
    Ok(())
}
