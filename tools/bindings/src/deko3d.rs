use std::path::Path;

pub fn generate(devkitpro: &Path, switch_args: &[String]) -> bindgen::Bindings {
    crate::base()
        .header(devkitpro.join("libnx/include/deko3d.h").to_string_lossy())
        .clang_args(switch_args)
        .allowlist_type("(Dk|tag_Dk).*")
        .allowlist_function("dk.*")
        .allowlist_var("(Dk|DK_).*")
        .blocklist_var("DK_GPU_ADDR_INVALID")
        .merge_extern_blocks(true)
        .derive_default(false)
        .no_partialeq("Dk(DebugFunc|AllocFunc|FreeFunc|CmdBufAddMemFunc|DeviceMaker|CmdBufMaker)")
        .generate()
        .expect("deko3d bindings")
}
