mod index;

use std::collections::BTreeMap;
use std::sync::LazyLock;

use anyhow::Result;
use anyhow::ensure;
use regex::Regex;

pub const ROUTE_TABLE: &str = "人物线|顺序|区间|衔接与审校说明";
pub const FULL_SCENE_RANGE: (u32, u32) = (0, u32::MAX);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteNode {
    pub order: u32,
    pub sid: u32,
    pub ranges: Vec<(u32, u32)>,
    pub note: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteLine {
    pub name: String,
    pub nodes: Vec<RouteNode>,
}

static PC_PIECE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:s)?([0-9]+):)?pc([0-9]+)(?:[–~\-](?:pc)?([0-9]+))?$").expect("static regex pattern is valid")
});
static SCENE_RANGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^s?([0-9]+)(?:[–~-]s?([0-9]+))?$").expect("static regex pattern is valid"));

fn clean(s: &str) -> String {
    s.trim().trim_matches('`').trim().to_owned()
}

pub fn parse_scope(raw: &str) -> Result<(u32, Vec<(u32, u32)>)> {
    let text = raw.replace('`', "");
    let text = text.trim();
    ensure!(!text.is_empty(), "empty route scope");
    if let Some(cap) = SCENE_RANGE.captures(text) {
        let first: u32 = cap[1].parse()?;
        let last: u32 = cap.get(2).map_or(first, |m| m.as_str().parse().unwrap_or(first));
        ensure!(
            first == last,
            "route line must stay within one scene: {text}; split cross-scene jumps into separate rows"
        );
        return Ok((first, vec![FULL_SCENE_RANGE]));
    }
    let mut sid = None;
    let mut ranges = Vec::new();
    for piece in text.split('、') {
        let piece = piece.trim();
        let cap = PC_PIECE
            .captures(piece)
            .ok_or_else(|| anyhow::anyhow!("invalid route pc range {piece} in {text}"))?;
        if let Some(s) = cap.get(1) {
            let v: u32 = s.as_str().parse()?;
            if let Some(prev) = sid {
                ensure!(prev == v, "route line mixes scenes s{prev} and s{v}: {text}");
            }
            sid = Some(v);
        } else {
            ensure!(sid.is_some(), "pc range {piece} lacks scene number in {text}");
        }
        let lo: u32 = cap[2].parse()?;
        let hi: u32 = cap.get(3).map_or(lo, |m| m.as_str().parse().unwrap_or(lo));
        ensure!(lo <= hi, "inverted pc range {piece} in {text}");
        ranges.push((lo, hi));
    }
    let sid = sid.ok_or_else(|| anyhow::anyhow!("missing scene in {text}"))?;
    ranges.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::new();
    for (lo, hi) in ranges {
        if let Some(last) = merged.last_mut()
            && lo <= last.1.saturating_add(1)
        {
            last.1 = last.1.max(hi);
        } else {
            merged.push((lo, hi));
        }
    }
    Ok((sid, merged))
}

pub fn parse_chains(raw: &str) -> Result<Vec<RouteLine>> {
    let mut table = String::new();
    let mut order_map: BTreeMap<String, Vec<RouteNode>> = BTreeMap::new();
    for (i, line) in raw.lines().map(str::trim).enumerate() {
        if !line.starts_with('|') {
            table.clear();
            continue;
        }
        let n = i + 1;
        ensure!(line.ends_with('|'), "scenes.md:{n} route row missing terminator");
        let cells: Vec<_> = line[1..line.len() - 1].split('|').map(clean).collect();
        if line.trim_matches(['|', '-', ':', ' ']).is_empty() {
            continue;
        }
        if table.is_empty() {
            table = cells.join("|");
            continue;
        }
        if table != ROUTE_TABLE {
            continue;
        }
        ensure!(
            cells.len() == 4 && cells.iter().all(|c| !c.is_empty()),
            "scenes.md:{n} route row needs 4 non-empty cells"
        );
        let order: u32 = cells[1]
            .parse()
            .ok()
            .filter(|v| *v >= 1)
            .ok_or_else(|| anyhow::anyhow!("scenes.md:{n} invalid route order {}", cells[1]))?;
        let (sid, ranges) = parse_scope(&cells[2]).map_err(|e| anyhow::anyhow!("scenes.md:{n} {e}"))?;
        order_map.entry(cells[0].clone()).or_default().push(RouteNode {
            order,
            sid,
            ranges,
            note: cells[3].clone(),
            line: n,
        });
    }
    let mut out = Vec::new();
    for (name, mut nodes) in order_map {
        nodes.sort_by_key(|n| n.order);
        let expected: Vec<u32> = (1..=nodes.len() as u32).collect();
        ensure!(
            nodes.iter().map(|n| n.order).collect::<Vec<_>>() == expected,
            "route {name}: order must be 1..={} without gaps or duplicates",
            nodes.len()
        );
        for pair in nodes.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if a.sid == b.sid {
                for (lo1, hi1) in &a.ranges {
                    for (lo2, hi2) in &b.ranges {
                        ensure!(
                            *hi1 < *lo2 || *hi2 < *lo1,
                            "route {name}: overlapping pc ranges s{}:{}-{} and s{}:{}-{} at steps {} and {}",
                            a.sid,
                            lo1,
                            hi1,
                            b.sid,
                            lo2,
                            hi2,
                            a.order,
                            b.order
                        );
                    }
                }
            }
        }
        out.push(RouteLine { name, nodes });
    }
    if raw.contains("<!-- yu:table scenes.routes_order -->") {
        ensure!(!out.is_empty(), "scenes.md scenes.routes_order table is empty");
    }
    Ok(out)
}

impl RouteNode {
    pub(crate) fn is_full_scene(&self) -> bool {
        self.ranges.len() == 1 && self.ranges[0] == FULL_SCENE_RANGE
    }

    pub(crate) fn scope_label(&self) -> String {
        if self.is_full_scene() {
            return format!("s{}", self.sid);
        }
        let body = self
            .ranges
            .iter()
            .map(|(a, b)| {
                if a == b {
                    format!("pc{a}")
                } else {
                    format!("pc{a}–{b}")
                }
            })
            .collect::<Vec<_>>()
            .join("、");
        format!("s{}:{body}", self.sid)
    }
}

impl RouteLine {
    pub fn matches(&self, sid: u32, pc: u32) -> bool {
        self.nodes
            .iter()
            .any(|n| n.sid == sid && n.ranges.iter().any(|(lo, hi)| *lo <= pc && pc <= *hi))
    }
}

pub(super) fn key_num_hash(name: &str, order: u32) -> String {
    use sha2::Digest;
    use sha2::Sha256;

    let mut hasher = Sha256::new();
    hasher.update(name.as_bytes());
    hasher.update(order.to_le_bytes());
    format!("{:x}", hasher.finalize())[..16].to_owned()
}
