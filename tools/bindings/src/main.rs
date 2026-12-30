use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use bindgen::EnumVariation;
use bindgen::RustEdition;
use bindgen::RustTarget;

mod alsa;
mod apple;
mod deko3d;
mod libnx;

const ALSA_TAG: &str = "v1.2.16.1";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn devkitpro() -> PathBuf {
    let dir = env::var_os("DEVKITPRO").unwrap_or_else(|| {
        panic!("set DEVKITPRO; the Switch bindings are generated inside the devkitPro image (tools/build)")
    });
    PathBuf::from(dir)
}

fn switch_clang_args(devkitpro: &Path) -> Vec<String> {
    let devkita64 = devkitpro.join("devkitA64");
    let newlib = devkita64.join("aarch64-none-elf/include");
    assert!(newlib.join("stdint.h").is_file(), "missing {}", newlib.display());
    let libnx = devkitpro.join("libnx/include");
    assert!(libnx.join("deko3d.h").is_file(), "missing {}", libnx.display());
    [
        "--target=aarch64-none-elf".to_string(),
        "-nostdinc".to_string(),
        format!("-isystem{}", gcc_internal_include(&devkita64).display()),
        format!("-isystem{}", newlib.display()),
        format!("-isystem{}", libnx.display()),
        "-D__SWITCH__".to_string(),
    ]
    .to_vec()
}

fn gcc_internal_include(devkita64: &Path) -> PathBuf {
    let versions = fs::read_dir(devkita64.join("lib/gcc/aarch64-none-elf")).expect("devkitA64 gcc");
    let includes: Vec<PathBuf> = versions
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("include"))
        .filter(|include| include.join("stddef.h").is_file())
        .collect();
    match includes.as_slice() {
        [include] => include.clone(),
        _ => panic!("expected one gcc include dir under {}", devkita64.display()),
    }
}

fn alsa_include() -> PathBuf {
    if let Some(dir) = env::var_os("YU_BINDINGS_HEADERS") {
        return PathBuf::from(dir);
    }
    repo_root().join("target/bindings-src/alsa-lib/include")
}

fn fetch() {
    let dir = repo_root().join("target/bindings-src/alsa-lib");
    if dir.join(".git").is_dir() {
        eprintln!("{} already fetched", dir.display());
        return;
    }
    let status = std::process::Command::new("git")
        .args([
            "clone",
            "--quiet",
            "--depth",
            "1",
            "--branch",
            ALSA_TAG,
            "https://github.com/alsa-project/alsa-lib",
        ])
        .arg(&dir)
        .status()
        .expect("git");
    assert!(status.success(), "git clone alsa-lib");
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

fn main() {
    let args: Vec<String> = env::args().collect();
    let root = repo_root();
    match args.get(1).map(String::as_str) {
        Some("fetch") => fetch(),
        Some("deko3d") => {
            let devkitpro = devkitpro();
            write(
                &root.join("switch/src/deko3d/ffi/bindings.rs"),
                deko3d::generate(&devkitpro, &switch_clang_args(&devkitpro)),
            );
        }
        Some("libnx") => {
            let devkitpro = devkitpro();
            write(
                &root.join("crates/yu-nx/src/bindings.rs"),
                libnx::generate(&switch_clang_args(&devkitpro)),
            );
        }
        Some("apple") => write(&root.join("macos/src/bindings.rs"), apple::generate()),
        Some("alsa") => write(&root.join("linux/src/bindings.rs"), alsa::generate(&alsa_include())),
        _ => {
            eprintln!("usage: yu-bindgen <fetch|deko3d|libnx|apple|alsa>");
            std::process::exit(2);
        }
    }
}
