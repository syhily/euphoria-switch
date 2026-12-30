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

    let misans = root.join("localization/fonts/MiSans.ttf");
    println!("cargo:rerun-if-changed={}", misans.display());
    let sheet_fonts = [
        root.join("localization/fonts/OPPOSans.ttf"),
        root.join("localization/fonts/OPPOSerif.ttf"),
        root.join("localization/fonts/MiSans.ttf"),
    ];
    for path in &sheet_fonts {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let tool_target = root.join("target/desktop-translation-tool");
    let cache_dir = root.join("target/linux-build");
    let prebuilt_yusub = cache_dir.join("localization.yusub");
    let yusub_src = if prebuilt_yusub.is_file() {
        println!("cargo:rerun-if-changed={}", prebuilt_yusub.display());
        Some(prebuilt_yusub)
    } else if root.join("game/pac/bn.ypf").is_file() {
        fs::create_dir_all(&cache_dir).expect("create target/linux-build");
        let tmp_yusub = cache_dir.join("localization.building.yusub");
        let _ = fs::remove_file(&tmp_yusub);
        let status = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &tool_target)
            .env_remove("PKG_CONFIG_LIBDIR")
            .env_remove("PKG_CONFIG_PATH")
            .env_remove("PKG_CONFIG_ALLOW_CROSS")
            .env_remove("FREETYPE2_STATIC")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("YU_AOT_RS")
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
            .arg(&tmp_yusub)
            .status()
            .expect("run yu-yusub");
        assert!(status.success(), "yu-yusub failed: {status}");
        fs::rename(&tmp_yusub, &prebuilt_yusub).expect("cache localization.yusub");
        println!("cargo:rerun-if-changed={}", prebuilt_yusub.display());
        Some(prebuilt_yusub)
    } else {
        None
    };
    println!(
        "cargo:rerun-if-changed={}",
        root.join("localization/translate").display()
    );

    let glyph_sheet = cache_dir.join("glyph-sheet.yugs");
    let misans_subset = cache_dir.join("misans-subset.ttf");
    println!("cargo:rerun-if-env-changed=EUPHORIA_LINUX_GLYPH_SHEET");
    println!("cargo:rerun-if-env-changed=EUPHORIA_LINUX_GLYPH_SHEET_STYLES");
    if root.join("game/pac/bn.ypf").is_file()
        && std::env::var_os("EUPHORIA_LINUX_GLYPH_SHEET").is_none_or(|value| value != "0")
    {
        fs::create_dir_all(&cache_dir).expect("create target/linux-build");
        run_glyph_sheet(
            &root,
            &tool_target,
            &glyph_sheet,
            &sheet_fonts,
            Some((misans.clone(), misans_subset.clone())),
            std::env::var_os("EUPHORIA_LINUX_GLYPH_SHEET_STYLES"),
        );
    }
    let embedded_misans = if misans_subset.is_file() { misans_subset } else { misans };
    let fonts = [("MISANS_Z", embedded_misans)];
    if glyph_sheet.is_file() {
        println!("cargo:rerun-if-changed={}", glyph_sheet.display());
    }

    let mut codegen = String::new();
    for (sym, path) in &fonts {
        let zpath = compress_to(&out_dir, sym, path);
        codegen.push_str(&format!(
            "pub static {sym}: &[u8] = include_bytes!({});\n",
            rust_string_literal(&zpath)
        ));
    }
    if let Some(yusub) = &yusub_src {
        let yusub_z = compress_bytes_to(&out_dir, "YUSUB_Z", &fs::read(yusub).unwrap());
        codegen.push_str(&format!(
            "pub static YUSUB_Z: &[u8] = include_bytes!({});\n",
            rust_string_literal(&yusub_z)
        ));
    } else {
        codegen.push_str("pub static YUSUB_Z: &[u8] = &[];\n");
    }
    if glyph_sheet.is_file() {
        codegen.push_str(&format!(
            "pub static GLYPH_SHEET: &[u8] = include_bytes!({});\n",
            rust_string_literal(&glyph_sheet)
        ));
    } else {
        codegen.push_str("pub static GLYPH_SHEET: &[u8] = &[];\n");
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

    let spv_root = root.join("target/linux-build/spv");
    let mut spv_files: Vec<(String, PathBuf)> = Vec::new();
    collect_files(&spv_root, &spv_root, &mut spv_files);
    spv_files.retain(|(rel, _)| rel.ends_with(".spv") || rel.ends_with(".entries"));
    spv_files.sort_by(|a, b| a.0.cmp(&b.0));
    println!("cargo:rerun-if-changed={}", spv_root.display());
    codegen.push_str("pub static SPV_FILES: &[(&str, &[u8])] = &[\n");
    for (rel, path) in &spv_files {
        let zpath = compress_to(&out_dir, &format!("spv_{}", assets_hash(rel)), path);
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

fn run_glyph_sheet(
    root: &Path,
    tool_target: &Path,
    out: &Path,
    fonts: &[PathBuf],
    subset: Option<(PathBuf, PathBuf)>,
    styles: Option<std::ffi::OsString>,
) {
    let mut command = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    command
        .current_dir(root)
        .env("CARGO_TARGET_DIR", tool_target)
        .env_remove("PKG_CONFIG_LIBDIR")
        .env_remove("PKG_CONFIG_PATH")
        .env_remove("PKG_CONFIG_ALLOW_CROSS")
        .env_remove("FREETYPE2_STATIC")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("YU_AOT_RS")
        .args([
            "run",
            "--locked",
            "--release",
            "-q",
            "-p",
            "yu-translate",
            "--bin",
            "yu-glyph-sheet",
            "--",
        ])
        .arg(root.join("game"))
        .arg(out)
        .arg(root.join("localization/translate"));
    for font in fonts {
        command.arg("--font").arg(font);
    }
    if let Some(styles) = styles {
        command.arg("--styles").arg(styles);
    }
    command.arg("--subtitles").arg(root.join("localization/subtitles"));
    if let Some((source, out)) = subset {
        command.arg("--subset-source").arg(source).arg("--subset-font").arg(out);
    }
    command
        .arg("--watch")
        .arg(root.join("game"))
        .arg("--watch")
        .arg(root.join("localization/translate"))
        .arg("--watch")
        .arg(root.join("localization/subtitles"));
    for font in fonts {
        command.arg("--watch").arg(font);
    }
    let status = command.status().expect("run yu-glyph-sheet");
    assert!(status.success(), "yu-glyph-sheet failed: {status}");
}
