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

    pub(crate) fn route_line(&self, name: &str) -> Option<&RouteLine> {
        self.routes_order.iter().find(|r| r.name == name)
    }

    pub(crate) fn route_lines_json(&self) -> Value {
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

    pub(crate) fn check_route_lines(&self, rows: &[Value]) -> Result<()> {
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
