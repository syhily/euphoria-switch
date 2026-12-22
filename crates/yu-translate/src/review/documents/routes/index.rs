use std::collections::BTreeMap;
use std::collections::BTreeSet;

use anyhow::Result;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::documents::Index;
use crate::review::documents::routes::RouteLine;
use crate::review::documents::routes::parse_chains;
use crate::review::documents::source_path;

impl Index {
    pub(crate) fn parse_routes(&mut self, raw: &str) -> Result<()> {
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
                        let full = n.is_full_scene();
                        let label = n.scope_label();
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
                let doc_id = format!(
                    "route:{}",
                    crate::review::documents::routes::key_num_hash(&line.name, node.order)
                );
                let title = format!("人物线 · {} · 第 {} 段", line.name, node.order);
                self.docs.insert(
                    doc_id,
                    json!({
                        "id": format!("route:{}", crate::review::documents::routes::key_num_hash(&line.name, node.order)),
                        "title": title,
                        "path": source_path("scenes.md"),
                        "line": node.line,
                        "excerpt": format!("{}（{}）", node.note, node.scope_label()),
                        "kind": "route",
                    }),
                );
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    #[test]
    fn parses_single_scene_scopes_and_ranges() {
        assert_eq!(
            crate::review::documents::routes::parse_scope("s190").unwrap(),
            (190, vec![(0, u32::MAX)])
        );
        assert_eq!(
            crate::review::documents::routes::parse_scope("s425:pc2–47、pc109–121").unwrap(),
            (425, vec![(2, 47), (109, 121)])
        );
        assert_eq!(
            crate::review::documents::routes::parse_scope("s183:pc232").unwrap(),
            (183, vec![(232, 232)])
        );
        assert!(crate::review::documents::routes::parse_scope("s190–193").is_err());
        assert!(crate::review::documents::routes::parse_scope("s183:pc2、s184:pc4").is_err());
        assert!(crate::review::documents::routes::parse_scope("pc10").is_err());
    }

    #[test]
    fn chains_require_contiguous_order_and_disjoint_ranges() {
        let good = "## 人物线连读\n<!-- yu:table scenes.routes_order -->\n\n| 人物线 | 顺序 | 区间 | 衔接与审校说明 |\n| --- | ---: | --- | --- |\n| 测试线 | 1 | s190 | 开场 |\n| 测试线 | 2 | s425:pc2–47、pc109–121 | 后段 |\n\n<!-- yu:end -->\n";
        let lines = super::parse_chains(good).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].nodes.len(), 2);
        assert!(lines[0].matches(425, 20));
        assert!(!lines[0].matches(425, 60));

        let dup_order = good.replace("| 测试线 | 2 |", "| 测试线 | 1 |");
        assert!(super::parse_chains(&dup_order).is_err());

        let overlap = good.replace("| s425:pc2–47、pc109–121 |", "| s190 |");
        assert!(super::parse_chains(&overlap).is_err());
    }
}
