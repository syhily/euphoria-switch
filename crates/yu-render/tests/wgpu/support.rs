use yu_format::Codec;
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
    try_test_renderer_with(TextureStore::new(
        Box::new(MemSource::new(Codec::Cp932)),
        Codec::Cp932,
        Vec::new(),
    ))
}

pub(crate) fn try_test_renderer_with(textures: TextureStore) -> Option<WgpuRenderer> {
    if !yu_render::wgpu::gpu_adapter_available() {
        return None;
    }
    WgpuRenderer::new_with_context(
        textures,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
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
