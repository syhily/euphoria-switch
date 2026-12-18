fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("horizon") {
        return;
    }
    let devkitpro = std::env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".into());
    println!("cargo:rustc-link-search=native={devkitpro}/libnx/lib");
    println!("cargo:rustc-link-lib=static=deko3d");
    println!("cargo:rerun-if-env-changed=DEVKITPRO");
}
