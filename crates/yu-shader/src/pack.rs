pub struct EntryRow {
    pub name: String,
    pub workgroup: (u32, u32, u32),
}

pub struct Entries {
    pub plan_hash: Option<String>,
    pub rows: Vec<EntryRow>,
}

pub struct ManifestRow {
    pub key: String,
    pub file: String,
    pub program: &'static str,
    pub entry: &'static str,
}

pub fn parse_entries(text: &str) -> Entries {
    let mut entries = Entries {
        plan_hash: None,
        rows: Vec::new(),
    };
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(hash) = line.strip_prefix("# plan=") {
            entries.plan_hash = Some(hash.trim().to_string());
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else { continue };
        let mut numbers = parts.map(|part| part.parse().unwrap_or(1));
        let workgroup = match (numbers.next(), numbers.next(), numbers.next()) {
            (Some(x), Some(y), Some(z)) => (x, y, z),
            _ => (1, 1, 1),
        };
        entries.rows.push(EntryRow {
            name: name.to_string(),
            workgroup,
        });
    }
    entries
}

pub fn entries_text(plan_hash: &str, rows: &[String]) -> String {
    let mut text = format!("# plan={plan_hash}\n");
    text.push_str(&rows.join("\n"));
    text.push('\n');
    text
}

pub fn manifest_text(plan_hash: &str, stages: usize, rows: &[ManifestRow]) -> String {
    let mut text = format!("# plan={plan_hash} stages={stages}\n");
    for row in rows {
        text.push_str(&format!("{}\t{}\t{}\t{}\n", row.key, row.file, row.program, row.entry));
    }
    text
}
