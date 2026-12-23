use yu_gfx::CopyId;
use yu_gfx::CopyKind;
use yu_gfx::CopyOp;
use yu_gfx::CopyRegion;
use yu_gfx::CopySource;
use yu_gfx::CopyTiming;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_render::core::TextureStore;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::MemSource;

pub(crate) fn try_test_renderer() -> Option<WgpuRenderer> {
    try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new()))
}

pub(crate) fn try_test_renderer_with(textures: TextureStore) -> Option<WgpuRenderer> {
    if !crate::support::gpu_adapter_available() {
        return None;
    }
    WgpuRenderer::new_with_context(
        textures,
        crate::support::test_gpu_context().expect("gpu adapter available"),
    )
    .ok()
}

pub(crate) fn copy(id: u64) -> Pass {
    let dest = LayerId::new(format!("copy-{id}"));
    Pass {
        target: PassTarget::Texture(dest.clone()),
        clear: None,
        ops: vec![Op::Copy(CopyOp {
            seq: id,
            id: CopyId(id),
            kind: CopyKind::Copy2,
            source: CopySource::Screen(LayerId::new("screen")),
            source_texture: None,
            dest_texture_before: None,
            blank_if_source_missing: false,
            texts: Vec::new(),
            dest,
            region: CopyRegion::Full,
            timing: CopyTiming::CommandCurrent,
            status: OpStatus::Executable,
        })],
    }
}

pub(crate) fn test_gpu_context() -> Option<yu_render::wgpu::GpuContext> {
    static CONTEXT: std::sync::OnceLock<Option<yu_render::wgpu::GpuContext>> = std::sync::OnceLock::new();
    let ctx = CONTEXT
        .get_or_init(|| yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default()).ok())
        .clone();
    if ctx.is_none() && std::env::var_os("YU_REQUIRE_GPU").is_some_and(|v| v == "1") {
        panic!("YU_REQUIRE_GPU=1 but no wgpu adapter is available for tests");
    }
    ctx
}

pub(crate) fn gpu_adapter_available() -> bool {
    test_gpu_context().is_some()
}
