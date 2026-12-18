use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    bake_pointers(&manifest, &out);

    println!("cargo:rerun-if-changed=src/horizon.c");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("horizon") {
        return;
    }
    let library = out.join("libyu_horizon.a");
    let cc = env::var("CC")
        .unwrap_or_else(|_| "/opt/devkitpro/devkitA64/bin/aarch64-none-elf-gcc".into());
    let ar = env::var("AR")
        .unwrap_or_else(|_| "/opt/devkitpro/devkitA64/bin/aarch64-none-elf-ar".into());
    let source = manifest.join("src/horizon.c");
    let object = out.join("horizon.o");
    let mut compile = Command::new(&cc);
    compile.arg("-c").arg(&source).arg("-o").arg(&object).args([
        "-fPIE",
        "-D__SWITCH__",
        "-march=armv8-a+crc+crypto",
        "-I/opt/devkitpro/libnx/include",
    ]);
    run(&mut compile, "compiling the Horizon shim");
    run(
        Command::new(ar).arg("rcs").arg(&library).arg(&object),
        "archiving the Horizon shim",
    );

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static:+whole-archive=yu_horizon");
}

fn bake_pointers(manifest: &Path, out: &Path) {
    let mut meta = bake_cursor(manifest, out, "pointer.png", "ARROW", (4.0, 4.0));
    meta.push_str(&bake_cursor(manifest, out, "hand.png", "HAND", (9.0, 9.0)));
    fs::write(out.join("pointer_meta.rs"), meta).expect("write pointer metadata");
}

fn bake_cursor(
    manifest: &Path,
    out: &Path,
    source_name: &str,
    prefix: &str,
    hotspot: (f32, f32),
) -> String {
    let source = manifest.join("assets").join(source_name);
    println!("cargo:rerun-if-changed={}", source.display());
    let (width, height, rgba) = decode_rgba(&source, source_name);
    let row_bytes = width * 4;
    let padded_row = (row_bytes + 255) & !255;
    let mut padded = vec![0u8; padded_row * height];
    for row in 0..height {
        let start = row * row_bytes;
        padded[row * padded_row..row * padded_row + row_bytes]
            .copy_from_slice(&rgba[start..start + row_bytes]);
    }
    fs::write(
        out.join(format!("{}.rgba", prefix.to_ascii_lowercase())),
        padded,
    )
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
    let bytes =
        fs::read(source).unwrap_or_else(|error| panic!("read assets/{source_name}: {error}"));
    let mut decoder = rusty_png::Decoder::new(bytes.as_slice());
    decoder.set_transformations(
        rusty_png::Transformations::EXPAND
            | rusty_png::Transformations::STRIP_16
            | rusty_png::Transformations::ALPHA,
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

fn run(command: &mut Command, action: &str) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("failed to start {action}: {error}"));
    assert!(status.success(), "{action} failed: {status}");
}
