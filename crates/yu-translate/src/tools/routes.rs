use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;

use crate::tools::Project;
use crate::tools::option;

pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let want_name = option(&mut args, "--name")?;
    ensure!(args.is_empty(), "routes [--name NAME]");
    let docs = p.documents()?;
    docs.check_samples(&p.all()?.text)?;
    if docs.routes_order.is_empty() {
        bail!("scenes.md has no scenes.routes_order table");
    }
    let mut matched = 0;
    for line in &docs.routes_order {
        if let Some(w) = &want_name
            && w != &line.name
        {
            continue;
        }
        matched += 1;
        let scene_count = line
            .nodes
            .iter()
            .map(|n| n.sid)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        println!("{}\t{} nodes\t{} scenes", line.name, line.nodes.len(), scene_count);
        if want_name.is_some() {
            for node in &line.nodes {
                let scope = if node.ranges.len() == 1 && node.ranges[0] == (0, u32::MAX) {
                    format!("s{}", node.sid)
                } else {
                    let pcs = node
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
                    format!("s{}:{}", node.sid, pcs)
                };
                println!("  {}\t{}\t{}", node.order, scope, node.note);
            }
        }
    }
    if let Some(w) = &want_name {
        ensure!(
            matched > 0,
            "unknown route line {w:?}; run `yu-translate routes` to list names"
        );
    }
    Ok(0)
}
