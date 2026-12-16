//! Reader for `reverse/evidence/*.flat.tsv` (reverse/scripts/flatten_evidence.py): one `path<TAB>value`
//! row per leaf, values in compact JSON. Tests pass the file itself through `include_str!` so the
//! Rust expectation is the evidence file (RE-GOAL.md phase Ⅰ).

pub(crate) fn rows(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (path, value) = line.split_once('\t').expect("path<TAB>value");
            (path.to_string(), value.to_string())
        })
        .collect()
}

pub(crate) fn get<'a>(rows: &'a [(String, String)], path: &str) -> &'a str {
    rows.iter()
        .find(|(p, _)| p == path)
        .unwrap_or_else(|| panic!("missing evidence path {path}"))
        .1
        .as_str()
}
