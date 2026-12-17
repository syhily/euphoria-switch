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

pub(crate) fn int(value: &str) -> i64 {
    value.trim().parse().expect("integer")
}
