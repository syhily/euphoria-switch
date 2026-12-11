use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/sdl_shim.c");
    println!("cargo:rerun-if-changed=src/horizon.c");
    println!("cargo:rerun-if-changed=src/tls.c");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("horizon") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let library = out.join("libyu_sdl_shim.a");
    let cc = env::var("CC")
        .unwrap_or_else(|_| "/opt/devkitpro/devkitA64/bin/aarch64-none-elf-gcc".into());
    let ar = env::var("AR")
        .unwrap_or_else(|_| "/opt/devkitpro/devkitA64/bin/aarch64-none-elf-ar".into());
    let pkg_config = env::var("PKG_CONFIG").unwrap_or_else(|_| {
        "/opt/devkitpro/portlibs/switch/bin/aarch64-none-elf-pkg-config".into()
    });
    let cflags = Command::new(&pkg_config)
        .args(["--cflags", "sdl2"])
        .output()
        .expect("pkg-config --cflags sdl2");
    assert!(cflags.status.success(), "SDL2 CFLAGS query failed");
    let mut objects = Vec::new();
    for name in ["sdl_shim", "horizon", "tls"] {
        let source = manifest.join(format!("src/{name}.c"));
        let object = out.join(format!("{name}.o"));
        let mut compile = Command::new(&cc);
        compile.arg("-c").arg(&source).arg("-o").arg(&object).args([
            "-fPIE",
            "-D__SWITCH__",
            "-march=armv8-a+crc+crypto",
        ]);
        for flag in String::from_utf8_lossy(&cflags.stdout).split_whitespace() {
            compile.arg(flag);
        }
        run(&mut compile, "compiling the Horizon shim");
        objects.push(object);
    }
    run(
        Command::new(ar).arg("rcs").arg(&library).args(&objects),
        "archiving the Horizon shim",
    );

    let libs = Command::new(pkg_config)
        .args(["--static", "--libs", "sdl2"])
        .output()
        .expect("pkg-config --static --libs sdl2");
    assert!(libs.status.success(), "SDL2 static link flags query failed");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static:+whole-archive=yu_sdl_shim");
    for flag in String::from_utf8_lossy(&libs.stdout).split_whitespace() {
        if let Some(path) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={path}");
        } else if let Some(lib) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}

fn run(command: &mut Command, action: &str) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("failed to start {action}: {error}"));
    assert!(status.success(), "{action} failed: {status}");
}
