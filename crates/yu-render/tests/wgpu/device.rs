use yu_render::wgpu::device::GpuBackend;

#[test]
fn gpu_backend_accepts_both_legacy_value_sets() {
    for value in ["dx12", "d3d12", "vulkan", "gl", "gles", "primary", "all"] {
        assert!(GpuBackend::parse(value).is_ok(), "`{value}` should be accepted");
    }

    for value in ["auto", "gles", "gl", "vulkan"] {
        assert!(GpuBackend::parse(value).is_ok(), "`{value}` should be accepted");
    }
    assert_eq!(GpuBackend::parse(""), Ok(GpuBackend::Auto));
    assert_eq!(GpuBackend::parse(" GLES "), Ok(GpuBackend::Gl));
}

#[test]
fn gpu_backend_rejects_unknown_with_single_message() {
    let error = GpuBackend::parse("metal").unwrap_err();
    assert!(
        error.contains("auto|primary|dx12"),
        "the message must list everything: {error}"
    );
}

#[test]
fn gpu_backend_roundtrips_through_as_str() {
    for backend in [
        GpuBackend::Auto,
        GpuBackend::Primary,
        GpuBackend::Dx12,
        GpuBackend::Vulkan,
        GpuBackend::Gl,
        GpuBackend::All,
    ] {
        assert_eq!(GpuBackend::parse(backend.as_str()), Ok(backend));
    }
}

#[test]
fn explicit_backend_selects_exact_backends() {
    assert_eq!(GpuBackend::Vulkan.backends(), Some(wgpu::Backends::VULKAN));
    assert_eq!(GpuBackend::Gl.backends(), Some(wgpu::Backends::GL));
    assert!(
        GpuBackend::Auto.backends().is_none(),
        "Auto lets the platform pick the order"
    );
}
