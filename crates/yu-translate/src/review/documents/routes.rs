use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::LazyLock;

use anyhow::Result;
use anyhow::ensure;
use regex::Regex;
use serde_json::Value;
use serde_json::json;

use crate::review::documents::Index;
use crate::review::documents::source_path;

pub const ROUTE_TABLE: &str = "人物线|顺序|区间|衔接与审校说明";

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

static PC_PIECE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(?:s)?([0-9]+):)?pc([0-9]+)(?:[–~\-](?:pc)?([0-9]+))?$").unwrap());
static SCENE_RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^s?([0-9]+)(?:[–~-]s?([0-9]+))?$").unwrap());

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
        return Ok((first, vec![(0, u32::MAX)]));
    }
    let mut sid = None;
    let mut ranges = Vec::new();
    for piece in text.split('、') {
        let piece = piece.trim();
        let cap = PC_PIECE
            .captures(piece)
            .ok_or_else(|| anyhow::anyhow!("invalid route pc range {piece} in {text}"))?;
        let this_sid: u32 = if let Some(s) = cap.get(1) {
            let v: u32 = s.as_str().parse()?;
            if let Some(prev) = sid {
                ensure!(prev == v, "route line mixes scenes s{prev} and s{v}: {text}");
            }
            sid = Some(v);
            v
        } else {
            sid.ok_or_else(|| anyhow::anyhow!("pc range {piece} lacks scene number in {text}"))?
        };
        let _ = this_sid;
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

impl RouteLine {
    pub fn matches(&self, sid: u32, pc: u32) -> bool {
        self.nodes
            .iter()
            .any(|n| n.sid == sid && n.ranges.iter().any(|(lo, hi)| *lo <= pc && pc <= *hi))
    }
}

impl Index {
    pub(super) fn parse_routes(&mut self, raw: &str) -> Result<()> {
        self.routes_order = parse_chains(raw)?;
        Ok(())
    }

    pub fn route_line(&self, name: &str) -> Option<&RouteLine> {
        self.routes_order.iter().find(|r| r.name == name)
    }

    pub fn route_lines_json(&self) -> Value {
        let arr: Vec<Value> = self
            .routes_order
            .iter()
            .map(|line| {
                let nodes: Vec<Value> = line
                    .nodes
                    .iter()
                    .map(|n| {
                        let full = n.ranges.len() == 1 && n.ranges[0] == (0, u32::MAX);
                        let label = if full {
                            format!("s{}", n.sid)
                        } else {
                            format!(
                                "s{}:{}",
                                n.sid,
                                n.ranges
                                    .iter()
                                    .map(|(a, b)| if a == b {
                                        format!("pc{a}")
                                    } else {
                                        format!("pc{a}–{b}")
                                    })
                                    .collect::<Vec<_>>()
                                    .join("、")
                            )
                        };
                        json!({
                            "order": n.order,
                            "sid": n.sid,
                            "sceneId": format!("s{}", n.sid),
                            "full": full,
                            "ranges": n.ranges.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
                            "label": label,
                            "note": n.note,
                            "line": n.line,
                        })
                    })
                    .collect();
                json!({
                    "name": line.name,
                    "nodes": nodes,
                    "sceneIds": nodes.iter().filter_map(|n| n["sceneId"].as_str()).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>(),
                })
            })
            .collect();
        Value::Array(arr)
    }

    pub fn check_route_lines(&self, rows: &[Value]) -> Result<()> {
        let mut pcs_by_scene: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for r in rows {
            if let Some(k) = r["key"].as_str()
                && let Some(rest) = k.strip_prefix("word:s")
                && let Some((sid_s, pc_s)) = rest.split_once(":pc")
                && let (Ok(sid), Ok(pc)) = (sid_s.parse::<u32>(), pc_s.parse::<u32>())
            {
                pcs_by_scene.entry(sid).or_default().insert(pc);
            }
        }
        if pcs_by_scene.is_empty() {
            return Ok(());
        }
        for line in &self.routes_order {
            for node in &line.nodes {
                let pcs = pcs_by_scene.get(&node.sid);
                if let Some(pcs) = pcs {
                    for (lo, hi) in &node.ranges {
                        let matched = pcs.iter().any(|pc| *lo <= *pc && *pc <= *hi);
                        ensure!(
                            matched,
                            "route {} step {} scope s{} pc {}–{} matches no manuscript entry",
                            line.name,
                            node.order,
                            node.sid,
                            lo,
                            hi
                        );
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn register_route_docs(&mut self) {
        for line in &self.routes_order {
            for node in &line.nodes {
                let doc_id = format!("route:{}", key_num_hash(&line.name, node.order));
                let title = format!("人物线 · {} · 第 {} 段", line.name, node.order);
                self.docs.insert(
                    doc_id,
                    json!({
                        "id": format!("route:{}", key_num_hash(&line.name, node.order)),
                        "title": title,
                        "path": source_path("scenes.md"),
                        "line": node.line,
                        "excerpt": format!("{}（{}）", node.note, node_label(node)),
                        "kind": "route",
                    }),
                );
            }
        }
    }
}

fn node_label(node: &RouteNode) -> String {
    let full = node.ranges.len() == 1 && node.ranges[0] == (0, u32::MAX);
    if full {
        format!("s{}", node.sid)
    } else {
        let body = node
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
        format!("s{sid}:{body}", sid = node.sid)
    }
}

fn key_num_hash(name: &str, order: u32) -> String {
    use sha2::Digest;
    use sha2::Sha256;

    let mut hasher = Sha256::new();
    hasher.update(name.as_bytes());
    hasher.update(order.to_le_bytes());
    format!("{:x}", hasher.finalize())[..16].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_scene_scopes_and_ranges() {
        assert_eq!(parse_scope("s190").unwrap(), (190, vec![(0, u32::MAX)]));
        assert_eq!(
            parse_scope("s425:pc2–47、pc109–121").unwrap(),
            (425, vec![(2, 47), (109, 121)])
        );
        assert_eq!(parse_scope("s183:pc232").unwrap(), (183, vec![(232, 232)]));
        assert!(parse_scope("s190–193").is_err());
        assert!(parse_scope("s183:pc2、s184:pc4").is_err());
        assert!(parse_scope("pc10").is_err());
    }

    #[test]
    fn chains_require_contiguous_order_and_disjoint_ranges() {
        let good = "## 人物线连读\n<!-- yu:table scenes.routes_order -->\n\n| 人物线 | 顺序 | 区间 | 衔接与审校说明 |\n| --- | ---: | --- | --- |\n| 测试线 | 1 | s190 | 开场 |\n| 测试线 | 2 | s425:pc2–47、pc109–121 | 后段 |\n\n<!-- yu:end -->\n";
        let lines = parse_chains(good).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].nodes.len(), 2);
        assert!(lines[0].matches(425, 20));
        assert!(!lines[0].matches(425, 60));

        let dup_order = good.replace("| 测试线 | 2 |", "| 测试线 | 1 |");
        assert!(parse_chains(&dup_order).is_err());

        let overlap = good.replace("| s425:pc2–47、pc109–121 |", "| s190 |");
        assert!(parse_chains(&overlap).is_err());
    }
}
