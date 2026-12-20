use std::env;
use std::fs;
use std::path::Path;

fn main() {
    let dir = "src/wgpu/shaders";
    for f in [
        "exact_compose_head.wgsl",
        "engine_row_lib.wgsl",
        "engine_row_dispatch.wgsl",
        "exact_compose_tail.wgsl",
    ] {
        println!("cargo:rerun-if-changed={dir}/{f}");
    }

    let head = fs::read_to_string(format!("{dir}/exact_compose_head.wgsl")).unwrap();
    let lib = fs::read_to_string(format!("{dir}/engine_row_lib.wgsl")).unwrap();
    let dispatch = fs::read_to_string(format!("{dir}/engine_row_dispatch.wgsl")).unwrap();
    let tail = fs::read_to_string(format!("{dir}/exact_compose_tail.wgsl")).unwrap();

    let out_dir = env::var("OUT_DIR").unwrap();
    fs::write(
        Path::new(&out_dir).join("exact_compose.wgsl"),
        format!("{head}\n{lib}\n{dispatch}\n{tail}\n"),
    )
    .unwrap();
}
