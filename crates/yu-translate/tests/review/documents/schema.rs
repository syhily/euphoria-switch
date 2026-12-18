use anyhow::Result;
use std::path::Path;
use yu_translate::review::documents::schema::*;
use yu_translate::review::documents::*;

#[test]
fn strict_documents_reject_silent_row_loss_and_invalid_references() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut sources = Index::load(&root)?.sources;
    for (file, needle, bad, code) in [
        ("glossary.md", "| 高遠恵輔 |", " 高遠恵輔 |", "TR102"),
        (
            "glossary.md",
            "| 高遠恵輔 |",
            "| 高遠恵輔 | 多余 |",
            "TR103",
        ),
        ("glossary.md", "| 日文 | 译法 |", "| 原词 | 译法 |", "TR104"),
        (
            "glossary.md",
            "glossary.people",
            "glossary.address",
            "TR111",
        ),
        ("glossary.md", "| 固定 |", "| 强制 |", "TR107"),
        ("examples.md", "  > ", "> ", "TR120"),
        ("scenes.md", "#逐句关联", "#不存在", "TR130"),
        ("checks.md", "<!-- yu:end -->", "", "TR110"),
        ("voices.md", "voices.profiles", "voices.missing", "TR111"),
    ] {
        let path = source_path(file);
        let original = sources[&path].clone();
        sources.insert(path.clone(), original.replacen(needle, bad, 1));
        let error = validate(&sources).unwrap_err().to_string();
        assert!(error.contains(code) && error.contains(file), "{error}");
        sources.insert(path, original);
    }
    Ok(())
}
