#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use yu_render::wgpu::shader_specs::collect_program_stages;
use yu_render::wgpu::shader_specs::pipeline_programs;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(args.get(1).map_or("switch/shaders", String::as_str));
    let index = dir.join("manifest.tsv");
    let manifest = std::fs::read_to_string(&index).map_err(|e| format!("{}: {e}", index.display()))?;
    let mut shipped = BTreeSet::new();
    for line in manifest.lines() {
        let (key, name) = line
            .split_once('\t')
            .ok_or_else(|| format!("{}: malformed line {line:?}", index.display()))?;
        if !dir.join(name).is_file() {
            return Err(format!("{}: lists missing file {name}", index.display()));
        }
        if !shipped.insert(key.to_owned()) {
            return Err(format!("{}: duplicate key {key}", index.display()));
        }
    }
    let mut listed_names: BTreeSet<&str> = BTreeSet::new();
    for line in manifest.lines() {
        if let Some((_, name)) = line.split_once('\t')
            && !listed_names.insert(name)
        {
            return Err(format!("{}: duplicate file entry {name}", index.display()));
        }
    }
    let stages = collect_program_stages(&pipeline_programs())?;
    let current: BTreeSet<String> = stages.iter().map(|s| s.key.clone()).collect();
    let missing: BTreeSet<String> = current.difference(&shipped).cloned().collect();
    let stale = shipped.difference(&current).count();
    if !missing.is_empty() || stale > 0 {
        return Err(format!(
            "{} is out of date: {} missing stage(s) ({}) and {stale} stale stage(s); \
             run ./switch/uam/docker-build.sh",
            dir.display(),
            missing.len(),
            missing.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    println!(
        "shader-dksh-check: {} shader stages match {}",
        current.len(),
        dir.display()
    );
    Ok(())
}
