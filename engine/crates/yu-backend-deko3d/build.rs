use std::env;
use std::path::PathBuf;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("horizon") {
        return;
    }
    let devkitpro = env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".into());
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let cc = env::var("CC").unwrap_or_else(|_| "/opt/devkitpro/devkitA64/bin/aarch64-none-elf-gcc".into());
    let source = manifest.join("src/ffi_inline.c");
    let object = out.join("ffi_inline.o");
    let status = std::process::Command::new(&cc)
        .arg("-c")
        .arg(&source)
        .arg("-o")
        .arg(&object)
        .arg("-fPIE")
        .arg("-D__SWITCH__")
        .arg("-march=armv8-a+crc+crypto")
        .arg(format!("-I{devkitpro}/libnx/include"))
        .status()
        .expect("compile ffi_inline.c");
    assert!(status.success(), "ffi_inline.c compile failed: {status}");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={devkitpro}/libnx/lib");
    println!("cargo:rustc-link-lib=static=ffi_inline");
    println!("cargo:rerun-if-changed=src/ffi_inline.c");
    println!("cargo:rerun-if-env-changed=DEVKITPRO");
}
