use std::collections::BTreeSet;
use std::path::PathBuf;

use yu_shader::stages;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("switch/shaders"));
    let src = PathBuf::from(
        args.get(2)
            .map(String::as_str)
            .unwrap_or("crates/yu-render/src/wgpu/shaders"),
    );
    let index = dir.join("manifest.tsv");
    let manifest =
        std::fs::read_to_string(&index).map_err(|e| format!("{}: {e}", index.display()))?;
    let mut shipped = BTreeSet::new();
    for line in manifest.lines() {
        let (key, name) = line
            .split_once('\t')
            .ok_or_else(|| format!("{}: malformed line {line:?}", index.display()))?;
        if !dir.join(name).is_file() {
            return Err(format!("{}: lists missing file {name}", index.display()));
        }
        shipped.insert(key.to_owned());
    }
    let stages = stages::collect(&src)?;
    let current: BTreeSet<String> = stages.iter().map(|stage| stage.key.clone()).collect();
    let missing: BTreeSet<String> = stages
        .iter()
        .filter(|stage| !shipped.contains(&stage.key))
        .map(|stage| stage.source.display().to_string())
        .collect();
    let stale = shipped.difference(&current).count();
    if !missing.is_empty() || stale > 0 {
        return Err(format!(
            "{} is out of date: {} changed shader source file(s) ({}) and {stale} stale stage(s); \
             run ./tools/uam/docker-build.sh",
            dir.display(),
            missing.len(),
            missing.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    println!(
        "dksh-check: {} shader stages match {}",
        current.len(),
        dir.display()
    );
    Ok(())
}
