use super::*;

pub(super) fn table(
    lines: &[&str],
    first: usize,
    end: usize,
    header: &str,
    starts: &BTreeSet<usize>,
    file: &str,
    errors: &mut Vec<String>,
) {
    let columns: Vec<_> = header.split('|').collect();
    let Some(begin) = (first..end).find(|&i| !lines[i].trim().is_empty()) else {
        errors.push(format!("{file}:{first} empty table"));
        return;
    };
    let last = (begin..end)
        .rfind(|&i| !lines[i].trim().is_empty())
        .unwrap();
    if !starts.contains(&begin) || last < begin + 2 {
        errors.push(format!(
            "{file}:{} [TR101] requires a GitHub-recognizable header, separator row, and data row",
            begin + 1
        ));
    }
    for i in begin..=last {
        let at = format!("{file}:{}", i + 1);
        let Some(values) = cells(lines[i]) else {
            errors.push(format!(
                "{at} [TR102] table rows must start and end with | and must not wrap inside a cell"
            ));
            continue;
        };
        if values.len() != columns.len()
            || values.iter().any(|c| c.trim_matches('`').trim().is_empty())
            || lines[i].contains("\\|")
        {
            errors.push(format!(
                "{at} [TR103] requires {} non-empty fields; use full-width ｜ inside cells: {header}",
                columns.len()
            ));
            continue;
        }
        if i == begin {
            if values != columns {
                errors.push(format!("{at} [TR104] expected header {header}"));
            }
        } else if i == begin + 1 {
            if !values.iter().all(|s| {
                let d = s.strip_prefix(':').unwrap_or(s);
                let d = d.strip_suffix(':').unwrap_or(d);
                d.len() >= 3 && d.bytes().all(|b| b == b'-')
            }) {
                errors.push(format!("{at} [TR105] invalid separator row"));
            }
        } else {
            if lines[i].trim_matches(['|', '-', ':', ' ']).is_empty()
                || starts.contains(&i)
                || values == columns
            {
                errors.push(format!(
                    "{at} [TR106] extra header or separator row inside table"
                ));
            }
            for (col, value) in columns.iter().zip(&values) {
                if *col == "级别" && !matches!(*value, "固定" | "参考" | "复核" | "禁用")
                {
                    errors.push(format!(
                        "{at} [TR107] unknown level {value}; expected 固定, 参考, 复核, or 禁用"
                    ));
                }
                if matches!(
                    *col,
                    "译法" | "对读译法" | "日文词形" | "保留词" | "日文触发词" | "关联名签"
                ) {
                    let sep = if matches!(*col, "译法" | "对读译法" | "保留词") {
                        '／'
                    } else {
                        '、'
                    };
                    let mut unique = BTreeSet::new();
                    if value
                        .split(sep)
                        .any(|v| v.trim().is_empty() || v != v.trim() || !unique.insert(v))
                    {
                        errors.push(format!(
                            "{at} [TR108] {col} has empty fields, spaces, or duplicates: {value}"
                        ));
                    }
                }
                if matches!(*col, "场号范围" | "场号" | "场景" | "阶段")
                    && (file.ends_with("scenes.md") && *col != "阶段"
                        || file.ends_with("h-scene-review.md"))
                {
                    static SCOPE: LazyLock<Regex> = LazyLock::new(|| {
                        Regex::new(
                            r"^s?[0-9]+(?:[–-]s?[0-9]+)?(?:(?:、| → )s?[0-9]+(?:[–-]s?[0-9]+)?)*$",
                        )
                        .unwrap()
                    });
                    if !SCOPE.is_match(value)
                        || value
                            .split(['、', '→'])
                            .any(|part| numbers(&part.replace('s', "")).is_empty())
                    {
                        errors.push(format!("{at} [TR109] invalid scene range {value}"));
                    }
                }
            }
        }
    }
}
