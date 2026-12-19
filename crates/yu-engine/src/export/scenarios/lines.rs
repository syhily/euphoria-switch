pub fn split_leading_command(line: &str) -> (Option<String>, Option<String>) {
    let mut chars: Vec<char> = line.chars().collect();
    let mut command = None;
    loop {
        let trimmed: String = chars.iter().skip_while(|c| c.is_whitespace()).collect();
        if !trimmed.starts_with('\u{5C}') {
            let text = trimmed.trim().to_string();
            return (command, (!text.is_empty()).then_some(text));
        }
        let Some((name, end)) = leading_command_end(&trimmed) else {
            return (command, None);
        };
        if command.is_none() {
            command = Some(name);
        }
        chars = trimmed.chars().skip(end).collect();
        if chars.iter().all(|c| c.is_whitespace()) {
            return (command, None);
        }
    }
}

pub(in crate::export) fn leading_command_end(line: &str) -> Option<(String, usize)> {
    let chars: Vec<char> = line.chars().collect();
    if chars.first() != Some(&'\u{5C}') {
        return None;
    }
    let mut i = 1usize;
    let mut name = String::new();
    while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.') {
        name.push(chars[i]);
        i += 1;
    }
    if name.is_empty() {
        return None;
    }
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if chars.get(i) != Some(&'(') {
        return Some((name, i));
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut j = i;
    while j < chars.len() {
        let c = chars[j];
        if in_string {
            match c {
                '\u{5C}' => {
                    j += 2;
                    continue;
                }
                '"' => in_string = false,
                _ => {}
            }
            j += 1;
            continue;
        }
        match c {
            '"' => in_string = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((name, j + 1));
                }
            }
            _ => {}
        }
        j += 1;
    }
    Some((name, chars.len()))
}

pub fn clean_line(line: &str, in_block: &mut bool) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if *in_block {
            if c == '*' && chars.get(i + 1) == Some(&'/') {
                *in_block = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.get(i + 1) {
                    out.push(*next);
                }
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            *in_block = true;
            i += 2;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        if c == '"' {
            in_string = true;
        }
        out.push(c);
        i += 1;
    }
    out
}
