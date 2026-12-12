fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("horizon") {
        return;
    }
    let devkitpro = std::env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".into());
    let mut build = cc::Build::new();
    build
        .file("src/zlib_horizon.c")
        .include(format!("{devkitpro}/portlibs/switch/include"))
        .include(format!("{devkitpro}/libnx/include"))
        .define("__SWITCH__", None)
        .flag("-fPIE")
        .flag("-march=armv8-a+crc+crypto")
        .compile("yu_zlib_horizon");
    println!("cargo:rustc-link-search=native={devkitpro}/portlibs/switch/lib");
    println!("cargo:rustc-link-lib=static=z");
    println!("cargo:rerun-if-changed=src/zlib_horizon.c");
    println!("cargo:rerun-if-env-changed=DEVKITPRO");
}
