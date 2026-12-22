#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::ZlibEncoder;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().expect("repo root").to_path_buf();
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));

    let fonts = [
        ("MISANS_Z", root.join("localization/fonts/MiSans.ttf")),
        ("OPPOSANS_Z", root.join("localization/fonts/OPPOSans.ttf")),
        ("OPPOSERIF_Z", root.join("localization/fonts/OPPOSerif.ttf")),
    ];
    for (_, path) in &fonts {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let tool_target = root.join("target/desktop-translation-tool");
    let prebuilt = root.join("target/macos-build/localization_translate.json");
    let translate_src = out_dir.join("localization_translate.json");
    if prebuilt.is_file() {
        fs::copy(&prebuilt, &translate_src).expect("copy prebuilt localization_translate.json");
    } else {
        let status = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &tool_target)
            .args([
                "run",
                "--locked",
                "-q",
                "-p",
                "yu-translate",
                "--bin",
                "pack-translation",
                "--",
            ])
            .arg("--input")
            .arg(root.join("localization/translate"))
            .arg("--output")
            .arg(&translate_src)
            .status()
            .expect("run pack-translation");
        assert!(status.success(), "pack-translation failed: {status}");
    }
    let yusub_src = out_dir.join("localization.yusub");
    let _ = fs::remove_file(&yusub_src);
    let prebuilt_yusub = root.join("target/macos-build/localization.yusub");
    if prebuilt_yusub.is_file() {
        fs::copy(&prebuilt_yusub, &yusub_src).expect("copy prebuilt localization.yusub");
    } else if root.join("game/pac/bn.ypf").is_file() {
        let status = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &tool_target)
            .args([
                "run",
                "--locked",
                "--release",
                "-q",
                "-p",
                "yu-devtools",
                "--bin",
                "yu-yusub",
                "--",
            ])
            .arg(root.join("game"))
            .arg(&translate_src)
            .arg(&yusub_src)
            .status()
            .expect("run yu-yusub");
        if !status.success() {
            println!("cargo:warning=yu-yusub failed ({status}); falling back to embedded JSON translation");
            let _ = fs::remove_file(&yusub_src);
        }
    }
    if prebuilt_yusub.is_file() {
        println!("cargo:rerun-if-changed={}", prebuilt_yusub.display());
    }
    println!(
        "cargo:rerun-if-changed={}",
        root.join("localization/translate").display()
    );

    let mut codegen = String::new();
    for (sym, rel) in [
        ("POINTER_NORMAL_Z", "localization/assets/pointers/pointer.png"),
        ("POINTER_CLICK_Z", "localization/assets/pointers/hand.png"),
    ] {
        let src = root.join(rel);
        println!("cargo:rerun-if-changed={}", src.display());
        let zpath = compress_to(&out_dir, sym, &src);
        codegen.push_str(&format!(
            "pub static {sym}: &[u8] = include_bytes!({});\n",
            rust_string_literal(&zpath)
        ));
    }
    for (sym, path) in &fonts {
        let zpath = compress_to(&out_dir, sym, path);
        codegen.push_str(&format!(
            "pub static {sym}: &[u8] = include_bytes!({});\n",
            rust_string_literal(&zpath)
        ));
    }
    if yusub_src.is_file() {
        let yusub_z = compress_bytes_to(&out_dir, "YUSUB_Z", &fs::read(&yusub_src).unwrap());
        codegen.push_str(&format!(
            "pub static YUSUB_Z: &[u8] = include_bytes!({});\n",
            rust_string_literal(&yusub_z)
        ));
        codegen.push_str("pub static TRANSLATE_JSON_Z: &[u8] = &[];\n");
    } else {
        let translate_z = compress_bytes_to(&out_dir, "TRANSLATE_JSON_Z", &fs::read(&translate_src).unwrap());
        codegen.push_str(&format!(
            "pub static TRANSLATE_JSON_Z: &[u8] = include_bytes!({});\n",
            rust_string_literal(&translate_z)
        ));
        codegen.push_str("pub static YUSUB_Z: &[u8] = &[];\n");
    }

    let assets_root = root.join("localization/assets");
    let mut assets: Vec<(String, PathBuf)> = Vec::new();
    collect_files(&assets_root, &assets_root, &mut assets);
    assets.sort_by(|a, b| a.0.cmp(&b.0));
    println!("cargo:rerun-if-changed={}", assets_root.display());
    codegen.push_str("pub static ASSETS: &[(&str, &[u8])] = &[\n");
    for (rel, path) in &assets {
        if !rel.to_ascii_lowercase().ends_with(".png") || rel.starts_with("pointers/") {
            continue;
        }
        let zpath = compress_to(&out_dir, &format!("asset_{}", assets_hash(rel)), path);
        codegen.push_str(&format!(
            "    ({rel:?}, include_bytes!({})),\n",
            rust_string_literal(&zpath)
        ));
    }
    codegen.push_str("];\n");

    let subtitles_root = root.join("localization/subtitles");
    let mut subtitles: Vec<(String, PathBuf)> = Vec::new();
    collect_files(&subtitles_root, &subtitles_root, &mut subtitles);
    subtitles.sort_by(|a, b| a.0.cmp(&b.0));
    println!("cargo:rerun-if-changed={}", subtitles_root.display());
    codegen.push_str("pub static SUBTITLES: &[(&str, &[u8])] = &[\n");
    for (rel, path) in &subtitles {
        if !rel.to_ascii_lowercase().ends_with(".ass") {
            continue;
        }
        let zpath = compress_to(&out_dir, &format!("sub_{}", assets_hash(rel)), path);
        codegen.push_str(&format!(
            "    ({rel:?}, include_bytes!({})),\n",
            rust_string_literal(&zpath)
        ));
    }
    codegen.push_str("];\n");

    fs::write(out_dir.join("embedded_assets.rs"), codegen).expect("write embedded_assets.rs");
}

fn rust_string_literal(path: impl AsRef<Path>) -> String {
    format!("{:?}", path.as_ref().to_string_lossy().replace('\\', "/"))
}

fn assets_hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn collect_files(base: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_files(base, &path, out);
        } else if path.is_file() {
            let rel = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push((rel, path));
        }
    }
}

fn compress_to(out_dir: &Path, name: &str, src: &Path) -> PathBuf {
    let data = fs::read(src).unwrap_or_else(|e| panic!("read {}: {e}", src.display()));
    compress_bytes_to(out_dir, name, &data)
}

fn compress_bytes_to(out_dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    let dst = out_dir.join(format!("{name}.z"));
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
    enc.write_all(data).unwrap();
    let compressed = enc.finish().unwrap();
    fs::write(&dst, &compressed).unwrap();
    dst
}
