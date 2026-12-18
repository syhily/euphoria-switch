fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("horizon") {
        return;
    }
    let devkitpro = std::env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".into());
    let mut build = cc::Build::new();
    build
        .file("src/ffi_inline.c")
        .include(format!("{devkitpro}/libnx/include"))
        .define("__SWITCH__", None)
        .flag("-fPIE")
        .flag("-march=armv8-a+crc+crypto")
        .compile("ffi_inline");
    println!("cargo:rustc-link-search=native={devkitpro}/libnx/lib");
    println!("cargo:rerun-if-env-changed=WOTLKNX_DEKO3D_DEBUG");
    if std::env::var_os("WOTLKNX_DEKO3D_DEBUG").is_some() {
        println!("cargo:rustc-link-lib=static=deko3dd");
    } else {
        println!("cargo:rustc-link-lib=static=deko3d");
    }
    println!("cargo:rerun-if-changed=src/ffi_inline.c");
    println!("cargo:rerun-if-env-changed=DEVKITPRO");
}
