use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use bindgen::EnumVariation;
use bindgen::RustEdition;
use bindgen::RustTarget;

const DEKO3D_TAG: &str = "v0.5.0";
const LIBNX_TAG: &str = "v4.12.0";
const ALSA_TAG: &str = "v1.2.16.1";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn headers_root() -> PathBuf {
    if let Some(dir) = env::var_os("YU_BINDINGS_HEADERS") {
        return PathBuf::from(dir);
    }
    if let Some(devkitpro) = env::var_os("DEVKITPRO") {
        let root = PathBuf::from(devkitpro);
        if root.join("deko3d/include/deko3d.h").is_file() && root.join("libnx/include/switch.h").is_file() {
            return root;
        }
    }
    repo_root().join("target/bindings-src")
}

fn fetch(root: &Path) {
    let sources = [
        ("deko3d", "https://github.com/devkitPro/deko3d", DEKO3D_TAG),
        ("libnx", "https://github.com/switchbrew/libnx", LIBNX_TAG),
        ("alsa-lib", "https://github.com/alsa-project/alsa-lib", ALSA_TAG),
    ];
    fs::create_dir_all(root).expect("create headers root");
    for (name, url, tag) in sources {
        let dir = root.join(name);
        if dir.join(".git").is_dir() {
            eprintln!("{} already fetched", dir.display());
            continue;
        }
        let status = std::process::Command::new("git")
            .args(["clone", "--quiet", "--depth", "1", "--branch", tag, url])
            .arg(&dir)
            .status()
            .expect("git");
        assert!(status.success(), "git clone {name}");
    }
}

fn libnx_include(base: &Path) -> PathBuf {
    let installed = base.join("libnx/include");
    if installed.join("switch.h").is_file() {
        return installed;
    }
    base.join("libnx/nx/include")
}

fn write(path: &Path, bindings: bindgen::Bindings) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create output parent");
    }
    bindings.write_to_file(path).expect("write bindings");
    let status = std::process::Command::new("rustfmt")
        .args(["--config-path", &repo_root().join("rustfmt.toml").display().to_string()])
        .args(["--edition", "2024"])
        .arg(path)
        .status()
        .expect("rustfmt");
    assert!(status.success(), "rustfmt {}", path.display());
    println!("wrote {}", path.display());
}

mod alsa;
mod apple;
mod deko3d;
mod libnx;

fn main() {
    let args: Vec<String> = env::args().collect();
    let target = args.get(1).map(String::as_str);
    let headers = headers_root();
    let root = repo_root();
    match target {
        Some("fetch") => fetch(&headers),
        Some("deko3d") => write(
            &root.join("switch/src/deko3d/ffi/bindings.rs"),
            deko3d::generate(&headers.join("deko3d/include")),
        ),
        Some("libnx") => write(
            &root.join("crates/yu-nx/src/bindings.rs"),
            libnx::generate(&libnx_include(&headers)),
        ),
        Some("apple") => write(&root.join("macos/src/bindings.rs"), apple::generate()),
        Some("alsa") => write(
            &root.join("linux/src/bindings.rs"),
            alsa::generate(&headers.join("alsa-lib/include")),
        ),
        _ => {
            eprintln!("usage: yu-bindgen <fetch|deko3d|libnx|apple|alsa>");
            std::process::exit(2);
        }
    }
}

fn base() -> bindgen::Builder {
    bindgen::builder()
        .use_core()
        .default_enum_style(EnumVariation::Consts)
        .rustified_non_exhaustive_enum("Dk[A-Z][A-Za-z0-9]*")
        .derive_debug(true)
        .derive_copy(true)
        .derive_hash(true)
        .derive_partialeq(true)
        .derive_eq(true)
        .layout_tests(false)
        .generate_comments(false)
        .rustfmt_configuration_file(Some(repo_root().join("rustfmt.toml")))
        .rust_target(RustTarget::nightly())
        .rust_edition(RustEdition::Edition2024)
        .raw_line("#![allow(dead_code, non_camel_case_types, non_snake_case, non_upper_case_globals, unreachable_pub)]")
        .raw_line(
            "#![allow(clippy::enum_variant_names, clippy::manual_div_ceil, clippy::missing_safety_doc, clippy::ptr_offset_with_cast, clippy::too_many_arguments, \
             clippy::undocumented_unsafe_blocks, clippy::useless_transmute)]",
        )
        .raw_line("#![allow(unused_unsafe)]")
}
