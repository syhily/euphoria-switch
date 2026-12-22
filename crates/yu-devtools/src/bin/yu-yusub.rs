#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_vm::translation::yusub::Yusub;

fn main() {
    if let Err(error) = run(std::env::args_os().skip(1).map(PathBuf::from).collect()) {
        eprintln!("yu-yusub: {error}");
        std::process::exit(2);
    }
}

fn run(mut args: Vec<PathBuf>) -> Result<(), String> {
    if args.len() != 3 {
        return Err("usage: yu-yusub <GAME_DATA_ROOT> <TRANSLATE_JSON> <OUTPUT.yusub>".to_string());
    }
    let out = args.pop().unwrap();
    let json_path = args.pop().unwrap();
    let game = args.pop().unwrap();

    let project = Project::discover(&game, None).map_err(|e| format!("discover {}: {e}", game.display()))?;
    let profile = PatchSelection::parse("tunnel")
        .map_err(|e| format!("parse tunnel patch: {e}"))?
        .profile(&project)
        .map_err(|e| format!("tunnel profile: {e}"))?;
    let source = project.open_source().map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&json_path).map_err(|e| format!("read {}: {e}", json_path.display()))?;
    let script_key = project
        .resolve_script_key(Some(yu_engine::SCRIPT_KEY))
        .map_err(|e| e.to_string())?
        .bytes;
    let loaded = yu_engine::translation::load_bytes(
        &bytes,
        &json_path.display().to_string(),
        &profile,
        source.as_ref(),
        None,
        script_key,
        false,
    )
    .map_err(|e| format!("load translation {}: {e}", json_path.display()))?;
    let aot = Yusub {
        table: loaded.table,
        display: loaded.display,
    };
    let encoded = aot.to_bytes().map_err(|e| format!("encode AOT: {e}"))?;
    Yusub::from_bytes(&encoded).map_err(|e| format!("verify AOT roundtrip: {e}"))?;
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    std::fs::write(&out, &encoded).map_err(|e| format!("write {}: {e}", out.display()))?;
    println!(
        "yu-yusub: wrote {} ({} bytes, from {} byte JSON; {})",
        out.display(),
        encoded.len(),
        bytes.len(),
        loaded.report.summary()
    );
    Ok(())
}
