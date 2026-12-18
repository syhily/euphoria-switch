use std::path::PathBuf;

fn main() {
    if std::env::var_os("CARGO_FEATURE_COMPILER").is_none() {
        return;
    }
    println!("cargo:rerun-if-env-changed=LIBUAM_DIR");
    let Some(dir) = std::env::var_os("LIBUAM_DIR") else {
        panic!(
            "set LIBUAM_DIR to a libuam install prefix (./tools/uam/docker-build.sh builds one)"
        );
    };
    let dir = PathBuf::from(dir);
    let lib = dir.join("lib/libuam.a");
    assert!(
        lib.is_file(),
        "{} is missing; build libuam with ./tools/uam/docker-build.sh",
        lib.display()
    );
    println!("cargo:rerun-if-changed={}", lib.display());
    println!(
        "cargo:rustc-link-search=native={}",
        dir.join("lib").display()
    );
    println!("cargo:rustc-link-lib=static=uam");
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=dylib=stdc++");
}
