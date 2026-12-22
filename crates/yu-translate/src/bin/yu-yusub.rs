#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use yu_format::key::SCRIPT_KEY;
use yu_format::translation::yusub::Yusub;

fn main() {
    if let Err(error) = run(std::env::args_os().skip(1).map(PathBuf::from).collect()) {
        eprintln!("yu-yusub: {error}");
        std::process::exit(2);
    }
}

fn run(mut args: Vec<PathBuf>) -> Result<(), String> {
    if args.len() != 3 {
        return Err("usage: yu-yusub <GAME_DATA_ROOT> <TRANSLATE_DIR> <OUTPUT.yusub>".to_string());
    }
    let out = args.pop().unwrap();
    let translate_dir = args.pop().unwrap();
    let game = args.pop().unwrap();

    let source = yu_translate::compile::open_game_source(&game)?;
    let loaded = yu_translate::compile::compile_dir(&translate_dir, source.as_ref(), SCRIPT_KEY, false)
        .map_err(|e| format!("compile translation {}: {e}", translate_dir.display()))?;
    let aot = Yusub {
        table: loaded.table,
        tunnel: loaded.tunnel,
    };
    let encoded = aot.to_bytes().map_err(|e| format!("encode yusub: {e}"))?;
    Yusub::from_bytes(&encoded).map_err(|e| format!("verify yusub roundtrip: {e}"))?;
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    std::fs::write(&out, &encoded).map_err(|e| format!("write {}: {e}", out.display()))?;
    println!(
        "yu-yusub: wrote {} ({} bytes; {})",
        out.display(),
        encoded.len(),
        loaded.report.summary()
    );
    Ok(())
}
