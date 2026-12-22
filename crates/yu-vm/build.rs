#![allow(clippy::unwrap_used)]

fn main() {
    println!("cargo:rustc-check-cfg=cfg(yu_aot)");
    println!("cargo:rerun-if-env-changed=YU_AOT_RS");
    if let Some(path) = std::env::var_os("YU_AOT_RS") {
        let path = std::fs::canonicalize(path).expect("YU_AOT_RS must point to yu-aot output");
        let archive = path.with_extension("yuir");
        println!("cargo:rerun-if-changed={}", archive.display());
        println!("cargo:rustc-env=YU_AOT_ARCHIVE={}", archive.display());
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rustc-env=YU_AOT_PATH={}", path.display());
        println!("cargo:rustc-cfg=yu_aot");
    }
}
