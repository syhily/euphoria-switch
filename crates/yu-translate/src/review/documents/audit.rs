mod index;

use std::collections::BTreeMap;

use anyhow::Result;
use anyhow::ensure;

use crate::review::documents::heading;
use crate::review::documents::schema;

#[derive(Default)]
pub(crate) struct Signals {
    triggers: BTreeMap<String, Vec<String>>,
    addresses: BTreeMap<(String, String), String>,
    pub(super) negative: Vec<(String, String)>,
}

fn rows<'a>(raw: &'a str, section: &str, header: &[&str]) -> Result<Vec<(usize, Vec<&'a str>)>> {
    let mut active = false;
    let mut found = false;
    let mut out = vec![];
    for (i, line) in raw.lines().map(str::trim).enumerate() {
        if let Some(t) = schema::section(line) {
            active = t == section;
            continue;
        }
        if line == "<!-- yu:end -->" {
            active = false;
            continue;
        }
        if let Some((_, t)) = heading(line) {
            active = t == section;
            continue;
        }
        if !active || !line.starts_with('|') || line.trim_matches(['|', '-', ':', ' ']).is_empty() {
            continue;
        }
        let n = i + 1;
        let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
        ensure!(
            line.ends_with('|') && cells.len() == header.len() && cells.iter().all(|s| !s.is_empty()),
            "{section}:L{n} invalid column count or content"
        );
        if !found {
            ensure!(cells == header, "{section}:L{n} bad table header");
            found = true;
        } else {
            out.push((n, cells));
        }
    }
    Ok(out)
}
