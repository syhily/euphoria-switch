pub fn rows(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (path, value) = line.split_once('\t').expect("path<TAB>value");
            (path.to_string(), value.to_string())
        })
        .collect()
}

pub fn get<'a>(rows: &'a [(String, String)], path: &str) -> &'a str {
    rows.iter()
        .find(|(p, _)| p == path)
        .unwrap_or_else(|| panic!("missing evidence path {path}"))
        .1
        .as_str()
}

pub fn children(rows: &[(String, String)], prefix: &str) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let head = format!("{prefix}.");
    for (path, _) in rows {
        if let Some(rest) = path.strip_prefix(&head) {
            if let Some((index, tail)) = rest.split_once('.') {
                if !tail.is_empty() {
                    if let Ok(index) = index.parse::<usize>() {
                        if out.last() != Some(&index) {
                            out.push(index);
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn ints(value: &str) -> Vec<i64> {
    let inner: String = value
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | ' '))
        .collect();
    if inner.is_empty() {
        return Vec::new();
    }
    inner
        .split(',')
        .map(|v| v.trim().parse().expect("integer"))
        .collect()
}

pub fn nested_u8(value: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut token = String::new();
    for ch in value.chars() {
        if ch.is_ascii_digit() || ch == '-' {
            token.push(ch);
        } else if !token.is_empty() {
            out.push(token.parse().expect("byte"));
            token.clear();
        }
    }
    if !token.is_empty() {
        out.push(token.parse().expect("byte"));
    }
    out
}

pub fn floats(value: &str) -> Vec<f64> {
    let inner = value.trim().trim_start_matches('[').trim_end_matches(']');
    if inner.trim().is_empty() {
        return Vec::new();
    }
    inner
        .split(',')
        .map(|v| v.trim().parse().expect("float"))
        .collect()
}

pub fn float(value: &str) -> f64 {
    value.trim().parse().expect("float")
}

pub fn int(value: &str) -> i64 {
    value.trim().parse().expect("integer")
}
