use std::path::PathBuf;
use yu_rt::{BootConfig, Vm};
use yu_vfs::{Codec, DirSource, Mount, YpfSource};

#[path = "../../../engine/crates/yu-host-switch/src/game_config.rs"]
mod game_config;

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let root = args
        .next()
        .ok_or("usage: yu-aot GAME OUTPUT.rs [PROFILE.tsv]")?;
    let output = args.next().ok_or("missing output file")?;
    let mut source = Mount::new(Codec::Cp932);
    if root.join("ysbin").is_dir() {
        source.push(Box::new(
            DirSource::open(&root, Codec::Cp932).map_err(|e| e.to_string())?,
        ));
    }
    let archive =
        YpfSource::open(root.join("pac/bn.ypf"), Codec::Cp932).map_err(|e| e.to_string())?;
    source.push(Box::new(archive));
    let cfg = BootConfig {
        script_key: game_config::SCRIPT_KEY,
        record_events: false,
        ..BootConfig::default()
    };
    let vm = Vm::boot(Box::new(source), cfg).map_err(|e| e.to_string())?;
    let profile = match args.next() {
        Some(path) => std::fs::read_to_string(path).map_err(|e| e.to_string())?,
        None => include_str!("hot.tsv").to_owned(),
    };
    let mut counts = std::collections::BTreeMap::new();
    for (i, line) in profile.lines().enumerate() {
        let mut cols = line.split_whitespace();
        let invalid = || format!("invalid AOT profile line {}", i + 1);
        let id = cols
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(invalid)?;
        let pc = cols
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(invalid)?;
        let hits = cols
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(invalid)?;
        if cols.next().is_some() || counts.insert((id, pc), hits).is_some() {
            return Err(invalid());
        }
    }
    let (code, archive) = vm.generate_aot(&counts).map_err(|e| e.to_string())?;
    std::fs::write(output.with_extension("yuir"), archive).map_err(|e| e.to_string())?;
    std::fs::write(output, code).map_err(|e| e.to_string())
}
