use std::path::Path;

pub fn generate(include: &Path) -> bindgen::Bindings {
    crate::base()
        .header(include.join("deko3d.h").to_string_lossy())
        .clang_arg(format!("-I{}", include.display()))
        .clang_arg("--target=aarch64-none-elf")
        .allowlist_type("(Dk|tag_Dk).*")
        .allowlist_function("dk.*")
        .allowlist_var("(Dk|DK_).*")
        .merge_extern_blocks(true)
        .derive_default(false)
        .no_partialeq("Dk(DebugFunc|AllocFunc|FreeFunc|CmdBufAddMemFunc|DeviceMaker|CmdBufMaker)")
        .generate()
        .expect("deko3d bindings")
}
