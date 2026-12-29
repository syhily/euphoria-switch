use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use flate2::Compression;
use flate2::write::ZlibEncoder;

#[allow(clippy::unwrap_used)]
fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    bake_fonts(&manifest.join("../localization/fonts"), &out);
    bake_pointers(&manifest.join("../localization/assets/pointers"), &out);
    bake_yusub(&out);
    println!("cargo:rerun-if-env-changed=DEVKITPRO");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("horizon") {
        let devkitpro = env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".into());
        println!("cargo:rustc-link-search=native={devkitpro}/libnx/lib");
        println!("cargo:rustc-link-lib=static=deko3d");
        println!("cargo:rustc-link-lib=dylib=nx");
        let probe = env::var_os("CARGO_FEATURE_GPU_PROBE").is_some();
        let gpu = env::var_os("CARGO_FEATURE_GPU").is_some();
        if probe || gpu {
            println!("cargo:rerun-if-env-changed=YU_DKSH_DIR");
            let dir = PathBuf::from(env::var_os("YU_DKSH_DIR").expect("set YU_DKSH_DIR to the shader-dksh output"));
            let dir = dir.canonicalize().expect("resolve shader-dksh output");
            println!("cargo:rerun-if-changed={}", dir.display());
            println!("cargo:rustc-env=YU_DKSH_DIR={}", dir.display());
            if gpu {
                embed_shaders(&dir, &out);
            }
        }
        if gpu && !probe {
            return;
        }
        compile_present_shaders(
            &manifest.join("shaders"),
            &out,
            &PathBuf::from(devkitpro).join("tools/bin/uam"),
        );
    }
}

fn embed_shaders(dir: &Path, out: &Path) {
    let manifest = fs::read_to_string(dir.join("manifest.tsv")).expect("shader-dksh manifest");
    let mut keys = std::collections::BTreeSet::new();
    let mut pack = String::from("&[\n");
    let mut used = 0usize;
    for line in manifest.lines() {
        let (key, name) = line.split_once('\t').expect("shader-dksh manifest row");
        assert!(key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()) && keys.insert(key));
        assert_eq!(name, format!("{key}.dksh"));
        let path = dir.join(name);
        let bytes = fs::read(&path).expect("read compiled DKSH");
        let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().expect("four-byte DKSH field")) as usize;
        assert!(bytes.len() >= 88 && word(0) == 0x48534b44 && word(4) == 24 && word(16) == 24 && word(20) == 1);
        assert!(word(8) == 256 && word(12).is_multiple_of(256) && word(8) + word(12) == bytes.len());
        assert!(
            (1..=255).contains(&word(32)) && word(44) <= 4096,
            "over-budget shader {name}"
        );
        used += word(12);
        pack.push_str(&format!("({key:?}, include_bytes!({path:?})),\n"));
    }
    assert!(
        !keys.is_empty() && used + 1024 <= 512 * 1024,
        "invalid DKSH code budget {used}"
    );
    pack.push(']');
    fs::write(out.join("shader_pack.rs"), pack).expect("write embedded shader pack");
}

fn compile_present_shaders(shaders_dir: &Path, out: &Path, default_uam: &Path) {
    println!("cargo:rerun-if-env-changed=UAM");
    let uam = env::var_os("UAM").map_or_else(
        || {
            if default_uam.is_file() {
                default_uam.to_path_buf()
            } else {
                PathBuf::from("uam")
            }
        },
        PathBuf::from,
    );
    for (file, stage) in [("present.vert", "vert"), ("present.frag", "frag")] {
        let src = shaders_dir.join(file);
        println!("cargo:rerun-if-changed={}", src.display());
        let dst = out.join(format!("{file}.dksh"));
        let status = Command::new(&uam)
            .arg("-s")
            .arg(stage)
            .arg("-o")
            .arg(&dst)
            .arg(&src)
            .status()
            .unwrap_or_else(|error| panic!("failed to run uam for {file}: {error}"));
        assert!(
            status.success(),
            "uam failed to compile {} with {status}",
            src.display()
        );
    }
}

fn bake_yusub(out: &Path) {
    println!("cargo:rerun-if-env-changed=YU_YUSUB");
    let content = match env::var_os("YU_YUSUB") {
        Some(path) => {
            let path = PathBuf::from(path);
            if path.is_file() {
                println!("cargo:rerun-if-changed={}", path.display());
                format!(
                    "pub(crate) const YUSUB_BYTES: &[u8] = include_bytes!({:?}).as_slice();\n",
                    path.to_string_lossy()
                )
            } else {
                "pub(crate) const YUSUB_BYTES: &[u8] = &[];\n".to_string()
            }
        }
        None => "pub(crate) const YUSUB_BYTES: &[u8] = &[];\n".to_string(),
    };
    fs::write(out.join("yusub.rs"), content).expect("write translation AOT metadata");
}

fn bake_fonts(fonts_dir: &Path, out: &Path) {
    let mut meta = String::new();
    for (file, const_name, out_name) in [
        ("OPPOSans.ttf", "OPPOSANS_Z", "opposans.ttf.z"),
        ("MiSans.ttf", "MISANS_Z", "misans.ttf.z"),
        ("OPPOSerif.ttf", "OPPOSERIF_Z", "opposerif.ttf.z"),
    ] {
        let source = fonts_dir.join(file);
        println!("cargo:rerun-if-changed={}", source.display());
        let raw = fs::read(&source).unwrap_or_else(|error| panic!("read {}: {error}", source.display()));
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
        enc.write_all(&raw).expect("compress host font");
        let compressed = enc.finish().expect("finish host font zlib stream");
        fs::write(out.join(out_name), &compressed).unwrap_or_else(|error| panic!("write {out_name}: {error}"));
        meta.push_str(&format!(
            "pub(crate) const {const_name}: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{out_name}\"));\n"
        ));
    }
    fs::write(out.join("font_z_meta.rs"), meta).expect("write font zlib metadata");
}

fn bake_pointers(manifest: &Path, out: &Path) {
    let mut meta = bake_cursor(manifest, out, "pointer.png", "ARROW", (4.0, 4.0));
    meta.push_str(&bake_cursor(manifest, out, "hand.png", "HAND", (9.0, 9.0)));
    fs::write(out.join("pointer_meta.rs"), meta).expect("write pointer metadata");
}

fn bake_cursor(manifest: &Path, out: &Path, source_name: &str, prefix: &str, hotspot: (f32, f32)) -> String {
    let source = manifest.join(source_name);
    println!("cargo:rerun-if-changed={}", source.display());
    let (width, height, rgba) = decode_rgba(&source, source_name);
    let row_bytes = width * 4;
    let padded_row = (row_bytes + 255) & !255;
    let mut padded = vec![0u8; padded_row * height];
    for row in 0..height {
        let start = row * row_bytes;
        padded[row * padded_row..row * padded_row + row_bytes].copy_from_slice(&rgba[start..start + row_bytes]);
    }
    fs::write(out.join(format!("{}.rgba", prefix.to_ascii_lowercase())), padded)
        .unwrap_or_else(|error| panic!("write {prefix} RGBA: {error}"));
    format!(
        "pub const {prefix}_SRC_W: u32 = {};\n\
         pub const {prefix}_SRC_H: u32 = {};\n\
         pub const {prefix}_ROW_BYTES: u32 = {};\n\
         pub const {prefix}_HOTSPOT_X: f32 = {:?};\n\
         pub const {prefix}_HOTSPOT_Y: f32 = {:?};\n",
        width, height, padded_row, hotspot.0, hotspot.1
    )
}

fn decode_rgba(source: &Path, source_name: &str) -> (usize, usize, Vec<u8>) {
    let bytes = fs::read(source).unwrap_or_else(|error| panic!("read assets/{source_name}: {error}"));
    let mut decoder = rusty_png::Decoder::new(bytes.as_slice());
    decoder.set_transformations(
        rusty_png::Transformations::EXPAND | rusty_png::Transformations::STRIP_16 | rusty_png::Transformations::ALPHA,
    );
    let mut reader = decoder
        .read_info()
        .unwrap_or_else(|error| panic!("open assets/{source_name}: {error}"));
    let mut rgba = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut rgba)
        .unwrap_or_else(|error| panic!("open assets/{source_name}: {error}"));
    assert_eq!(frame.color_type, rusty_png::ColorType::Rgba);
    (frame.width as usize, frame.height as usize, rgba)
}
