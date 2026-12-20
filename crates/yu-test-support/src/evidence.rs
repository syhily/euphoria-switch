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
        if let Some(rest) = path.strip_prefix(&head)
            && let Some((index, tail)) = rest.split_once('.')
            && !tail.is_empty()
            && let Ok(index) = index.parse::<usize>()
            && out.last() != Some(&index)
        {
            out.push(index);
        }
    }
    out
}

pub fn ints(value: &str) -> Vec<i64> {
    let inner: String = value.chars().filter(|c| !matches!(c, '[' | ']' | ' ')).collect();
    if inner.is_empty() {
        return Vec::new();
    }
    inner.split(',').map(|v| v.trim().parse().expect("integer")).collect()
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
    inner.split(',').map(|v| v.trim().parse().expect("float")).collect()
}

pub fn float(value: &str) -> f64 {
    value.trim().parse().expect("float")
}

pub fn int(value: &str) -> i64 {
    value.trim().parse().expect("integer")
}

pub fn parse_json(text: &str) -> yu_format::json::Value {
    yu_format::json::parse(text).expect("evidence JSON parses")
}

pub fn json_at<'a>(root: &'a yu_format::json::Value, path: &str) -> &'a yu_format::json::Value {
    let mut cur = root;
    if path.is_empty() {
        return cur;
    }
    for part in path.split('.') {
        if part.is_empty() {
            continue;
        }
        cur = match cur {
            yu_format::json::Value::Object(map) => map
                .get(part)
                .unwrap_or_else(|| panic!("missing JSON object key `{part}` at path `{path}`")),
            yu_format::json::Value::Array(items) => {
                let idx: usize = part
                    .parse()
                    .unwrap_or_else(|_| panic!("non-numeric array index `{part}` in `{path}`"));
                items
                    .get(idx)
                    .unwrap_or_else(|| panic!("array index {idx} out of bounds at `{path}`"))
            }
            other => panic!("cannot descend into `{other:?}` with `{part}` at path `{path}`"),
        };
    }
    cur
}

pub fn json_ints(v: &yu_format::json::Value) -> Vec<i64> {
    v.as_array()
        .expect("integer array")
        .iter()
        .map(|x| {
            x.as_f64()
                .map(|n| n as i64)
                .or_else(|| x.as_str().and_then(|s| s.parse::<i64>().ok()))
                .expect("integer value")
        })
        .collect()
}

pub fn json_u8s(v: &yu_format::json::Value) -> Vec<u8> {
    json_ints(v).into_iter().map(|n| n as u8).collect()
}

pub fn json_f64s(v: &yu_format::json::Value) -> Vec<f64> {
    v.as_array()
        .expect("float array")
        .iter()
        .map(|x| x.as_f64().expect("number"))
        .collect()
}

pub fn hex_bytes(text: &str) -> Vec<u8> {
    let text = text.strip_prefix("0x").unwrap_or(text);
    assert_eq!(text.len() % 2, 0, "hex string length must be even");
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).expect("hex byte"))
        .collect()
}
