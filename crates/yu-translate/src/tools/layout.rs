use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::key;
use crate::review::layout::addresses;
use crate::review::layout::audit;
use crate::review::layout::slots;
use crate::review::serialize;
use crate::review::write;
use crate::tools::Project;
use crate::tools::flag;
use crate::tools::option;
use crate::tools::read;
use crate::tools::val;

pub(super) fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let check = flag(&mut args, "--check");
    let out = option(&mut args, "--output")?.map_or_else(|| p.reports.join("layout"), PathBuf::from);
    let font = option(&mut args, "--font")?.unwrap_or_else(|| "MiSans".into());
    let mut settings = json!({"font":font,"size":20,"leading":24,"width":704,"height":100});
    for field in ["size", "leading", "width", "height"] {
        if let Some(value) = option(&mut args, &format!("--{field}"))? {
            settings[field] = json!(value.parse::<i32>()?);
        }
    }
    ensure!(
        args.is_empty(),
        "layout --check [--output DIR] [--font NAME] [--width PX --height PX --size PX --leading PX]"
    );
    let corpus = p.all()?;
    let positions = slots(&p.root, corpus.ids.iter().copied())?;
    if positions.is_null() {
        eprintln!("game/pac/bn.ypf not loaded; cannot check dynamic addresses");
    }
    let translations: BTreeMap<String, String> = read(&p.group("literals", ""))?
        .into_iter()
        .filter_map(|row| {
            let value = val(&row, "translation").trim();
            (!value.is_empty()).then(|| (key(&row).to_owned(), value.to_owned()))
        })
        .collect();
    let forms = addresses(&p.root, &translations)?;
    let empty = String::new();
    let mut items = vec![];
    for group in corpus
        .text
        .chunk_by(|a, b| a["line"].is_u64() && a["line"] == b["line"] && a["script_id"] == b["script_id"])
    {
        let sid = format!("s{}", group[0]["script_id"]);
        let dynamic = |r: &Value| positions[&sid].as_array().is_some_and(|v| v.contains(&r["pc"]));
        let names: &[String] = if group.iter().any(dynamic) {
            ensure!(
                !forms.is_empty(),
                "dynamic address forms not found in translation literals"
            );
            &forms
        } else {
            std::slice::from_ref(&empty)
        };
        for name in names {
            let mut text = String::new();
            for row in group {
                if dynamic(row) {
                    text.push_str(name);
                }
                text.push_str(val(row, "translation"));
            }
            items.push(json!({"key":key(&group[0]),"name":name,"text":text}));
        }
    }
    settings["items"] = Value::Array(items);
    let report = audit(&p.root, &settings)?;
    let rows = report["issues"].as_array().context("layout audit issues missing")?;
    let hard = rows.iter().filter(|r| r["hard"] == true).count();
    let path = out.join("layout.jsonl");
    write(&path, Some(&serialize(rows)))?;
    println!(
        "layout {} displays, {} hints, of which blocking {hard} · {}",
        report["checked"],
        rows.len(),
        path.display()
    );
    Ok(i32::from(check && hard > 0))
}
