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
    let yusub_src = out_dir.join("localization.yusub");
    let _ = fs::remove_file(&yusub_src);
    let prebuilt_yusub = root.join("target/windows-build/localization.yusub");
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
                "yu-translate",
                "--bin",
                "yu-yusub",
                "--",
            ])
            .arg(root.join("game"))
            .arg(root.join("localization/translate"))
            .arg(&yusub_src)
            .status()
            .expect("run yu-yusub");
        assert!(status.success(), "yu-yusub failed: {status}");
    }
    if prebuilt_yusub.is_file() {
        println!("cargo:rerun-if-changed={}", prebuilt_yusub.display());
    }
    println!(
        "cargo:rerun-if-changed={}",
        root.join("localization/translate").display()
    );

    let mut codegen = String::new();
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
    } else {
        codegen.push_str("pub static YUSUB_Z: &[u8] = &[];\n");
    }
    for (sym, rel) in [
        ("POINTER_NORMAL_Z", "localization/assets/pointers/pointer.png"),
        ("POINTER_CLICK_Z", "localization/assets/pointers/hand.png"),
    ] {
        let path = root.join(rel);
        println!("cargo:rerun-if-changed={}", path.display());
        let z = compress_to(&out_dir, sym, &path);
        codegen.push_str(&format!(
            "pub static {sym}: &[u8] = include_bytes!({});\n",
            rust_string_literal(&z)
        ));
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

    let dxc_arch_dir = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x64",
    };
    for (sym, fname) in [("DXCOMPILER_DLL_Z", "dxcompiler.dll"), ("DXIL_DLL_Z", "dxil.dll")] {
        let path = root
            .join("target/windows-build/dxc-win-v1.8.2502/bin")
            .join(dxc_arch_dir)
            .join(fname);
        if path.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
            let z = compress_to(&out_dir, sym, &path);
            codegen.push_str(&format!(
                "pub static {sym}: &[u8] = include_bytes!({});\n",
                rust_string_literal(&z)
            ));
        } else {
            codegen.push_str(&format!("pub static {sym}: &[u8] = &[];\n"));
        }
    }

    let icon_src = root.join("localization/icon.jpg");
    println!("cargo:rerun-if-changed={}", icon_src.display());
    let icon_z = compress_to(&out_dir, "ICON_JPG_Z", &icon_src);
    codegen.push_str(&format!(
        "pub static ICON_JPG_Z: &[u8] = include_bytes!({});\n",
        rust_string_literal(&icon_z)
    ));

    let dxil_dir = root.join("target/windows-build/dxil");
    println!("cargo:rerun-if-changed={}", dxil_dir.display());
    let mut dxil_files: Vec<(String, PathBuf)> = Vec::new();
    collect_files(&dxil_dir, &dxil_dir, &mut dxil_files);
    dxil_files.retain(|(rel, _)| rel.ends_with(".dxil") || rel.ends_with(".entries"));
    dxil_files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut stamp_hash: u64 = 0xcbf29ce484222325;
    codegen.push_str("pub static DXIL_FILES: &[(&str, &[u8])] = &[\n");
    for (rel, path) in &dxil_files {
        let raw = fs::read(path).unwrap_or_default();
        for b in rel.as_bytes().iter().chain(raw.iter()) {
            stamp_hash ^= u64::from(*b);
            stamp_hash = stamp_hash.wrapping_mul(0x100000001b3);
        }
        let zpath = compress_to(&out_dir, &format!("dxil_{}", assets_hash(rel)), path);
        codegen.push_str(&format!(
            "    ({rel:?}, include_bytes!({})),\n",
            rust_string_literal(&zpath)
        ));
    }
    codegen.push_str("];\n");
    codegen.push_str(&format!(
        "pub static DXIL_STAMP: &str = \"{:016x}\";\n",
        if dxil_files.is_empty() { 0 } else { stamp_hash }
    ));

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
