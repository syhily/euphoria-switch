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

    println!("cargo:rerun-if-env-changed=EUPHORIA_MACOS_UNIVERSAL");
    for framework in ["AudioToolbox", "CoreAudio", "CoreGraphics"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }

    let sheet_fonts = [
        root.join("localization/fonts/OPPOSans.ttf"),
        root.join("localization/fonts/OPPOSerif.ttf"),
        root.join("localization/fonts/MiSans.ttf"),
    ];
    let misans = root.join("localization/fonts/MiSans.ttf");
    let misans_subset = root.join("target/macos-build/misans-subset.ttf");
    for path in &sheet_fonts {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let tool_target = root.join("target/desktop-translation-tool");
    let yusub_src = out_dir.join("localization.yusub");
    let _ = fs::remove_file(&yusub_src);
    let prebuilt_yusub = root.join("target/macos-build/localization.yusub");
    if prebuilt_yusub.is_file() {
        fs::copy(&prebuilt_yusub, &yusub_src).expect("copy prebuilt localization.yusub");
    } else if root.join("game/pac/bn.ypf").is_file() {
        let status = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &tool_target)
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("PKG_CONFIG_LIBDIR")
            .env_remove("PKG_CONFIG_PATH")
            .env_remove("FREETYPE2_STATIC")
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

    let mut pack = Pack::default();

    let pointer_normal = pack.push_z(&read(&root.join("localization/assets/pointers/pointer.png")));
    let pointer_click = pack.push_z(&read(&root.join("localization/assets/pointers/hand.png")));
    for rel in [
        "localization/assets/pointers/pointer.png",
        "localization/assets/pointers/hand.png",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(rel).display());
    }
    let sheet = root.join("target/macos-build/glyph-sheet.yugs");
    println!("cargo:rerun-if-env-changed=EUPHORIA_MACOS_GLYPH_SHEET");
    println!("cargo:rerun-if-env-changed=EUPHORIA_MACOS_GLYPH_SHEET_STYLES");
    if std::env::var_os("EUPHORIA_MACOS_GLYPH_SHEET").is_none_or(|value| value != "0")
        && root.join("game/pac/bn.ypf").is_file()
    {
        run_glyph_sheet(
            &root,
            &tool_target,
            &sheet,
            &sheet_fonts,
            Some((misans.clone(), misans_subset.clone())),
            std::env::var_os("EUPHORIA_MACOS_GLYPH_SHEET_STYLES"),
        );
    }
    let embedded_fonts = [if misans_subset.is_file() { misans_subset } else { misans }];
    let fonts_z = [pack.push_z(&read(&embedded_fonts[0]))];

    let yusub_z = if yusub_src.is_file() {
        format!("Some({:?})", pack.push_z(&read(&yusub_src)))
    } else {
        "None".to_string()
    };

    if sheet.is_file() {
        println!("cargo:rerun-if-changed={}", sheet.display());
    }
    let glyph_sheet = if sheet.is_file() {
        format!("Some({:?})", pack.push_raw(&read(&sheet)))
    } else {
        "None".to_string()
    };

    let assets_root = root.join("localization/assets");
    let mut assets: Vec<(String, PathBuf)> = Vec::new();
    collect_files(&assets_root, &assets_root, &mut assets);
    assets.sort_by(|a, b| a.0.cmp(&b.0));
    println!("cargo:rerun-if-changed={}", assets_root.display());
    let mut asset_entries: Vec<(String, (usize, usize))> = Vec::new();
    for (rel, path) in &assets {
        if !rel.to_ascii_lowercase().ends_with(".png") || rel.starts_with("pointers/") {
            continue;
        }
        asset_entries.push((rel.clone(), pack.push_z(&read(path))));
    }

    let subtitles_root = root.join("localization/subtitles");
    let mut subtitles: Vec<(String, PathBuf)> = Vec::new();
    collect_files(&subtitles_root, &subtitles_root, &mut subtitles);
    subtitles.sort_by(|a, b| a.0.cmp(&b.0));
    println!("cargo:rerun-if-changed={}", subtitles_root.display());
    let mut subtitle_entries: Vec<(String, (usize, usize))> = Vec::new();
    for (rel, path) in &subtitles {
        if !rel.to_ascii_lowercase().ends_with(".ass") {
            continue;
        }
        subtitle_entries.push((rel.clone(), pack.push_z(&read(path))));
    }

    let pack_path = out_dir.join("localization_pack.bin");
    fs::write(&pack_path, &pack.bytes).expect("write localization_pack.bin");

    let mut codegen = String::new();
    codegen.push_str(&format!(
        "pub static POINTER_NORMAL_Z: (usize, usize) = {pointer_normal:?};\n"
    ));
    codegen.push_str(&format!(
        "pub static POINTER_CLICK_Z: (usize, usize) = {pointer_click:?};\n"
    ));
    codegen.push_str(&format!(
        "pub static FONTS_Z: [(usize, usize); {}] = {fonts_z:?};\n",
        fonts_z.len()
    ));
    codegen.push_str(&format!("pub static YUSUB_Z: Option<(usize, usize)> = {yusub_z};\n"));
    codegen.push_str(&format!(
        "pub static GLYPH_SHEET: Option<(usize, usize)> = {glyph_sheet};\n"
    ));
    codegen.push_str("pub static ASSETS: &[(&str, (usize, usize))] = &[\n");
    for (rel, range) in &asset_entries {
        codegen.push_str(&format!("    ({rel:?}, {range:?}),\n"));
    }
    codegen.push_str("];\n");
    codegen.push_str("pub static SUBTITLES: &[(&str, (usize, usize))] = &[\n");
    for (rel, range) in &subtitle_entries {
        codegen.push_str(&format!("    ({rel:?}, {range:?}),\n"));
    }
    codegen.push_str("];\n");

    let universal = std::env::var_os("EUPHORIA_MACOS_UNIVERSAL").is_some_and(|value| value == "1");
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if !universal || target_arch == "aarch64" {
        codegen.push_str(&format!("const PACK_LEN: usize = {};\n", pack.bytes.len()));
        codegen.push_str(
            "#[used]\n\
             #[unsafe(link_section = \"__DATA_CONST,__yulocal\")]\n\
             static LOCALIZATION_PACK: [u8; PACK_LEN] = *include_bytes!(concat!(env!(\"OUT_DIR\"), \"/localization_pack.bin\"));\n\
             fn read_pack_range(offset: usize, len: usize) -> Result<Vec<u8>, String> {\n\
             \x20   let end = offset.checked_add(len).ok_or(\"pack range overflow\")?;\n\
             \x20   LOCALIZATION_PACK\n\
             \x20       .get(offset..end)\n\
             \x20       .map(<[u8]>::to_vec)\n\
             \x20       .ok_or_else(|| \"embedded localization pack range out of bounds\".to_string())\n\
             }\n",
        );
    } else {
        codegen.push_str(
            "fn read_pack_range(offset: usize, len: usize) -> Result<Vec<u8>, String> {\n\
             \x20   crate::embedded_pack::read_shared_pack_range(offset, len)\n\
             }\n",
        );
    }

    fs::write(out_dir.join("embedded_assets.rs"), codegen).expect("write embedded_assets.rs");
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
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

fn compress_bytes(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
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
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("PKG_CONFIG_LIBDIR")
        .env_remove("PKG_CONFIG_PATH")
        .env_remove("FREETYPE2_STATIC")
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

#[derive(Default)]
struct Pack {
    bytes: Vec<u8>,
}

impl Pack {
    fn push_z(&mut self, data: &[u8]) -> (usize, usize) {
        let compressed = compress_bytes(data);
        let range = (self.bytes.len(), compressed.len());
        self.bytes.extend_from_slice(&compressed);
        range
    }

    fn push_raw(&mut self, data: &[u8]) -> (usize, usize) {
        let range = (self.bytes.len(), data.len());
        self.bytes.extend_from_slice(data);
        range
    }
}
