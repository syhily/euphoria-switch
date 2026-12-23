pub(crate) fn load_entry_module(
    device: &wgpu::Device,
    dir: &std::path::Path,
    label: &str,
    stem: &str,
    entry_point: &str,
    workgroup_size: (u32, u32, u32),
) -> Option<wgpu::ShaderModule> {
    if !device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS) {
        return None;
    }
    let bytes = std::fs::read(dir.join(format!("{stem}.{entry_point}.metallib"))).ok()?;
    let entry_points = [wgpu::PassthroughShaderEntryPoint {
        name: std::borrow::Cow::Borrowed(entry_point),
        workgroup_size,
    }];
    unsafe {
        // SAFETY: each .metallib was built offline from that exact WGSL entry point with Apple's metal/metallib
        // tools, and all referencing pipelines use an explicit wgpu pipeline layout.
        Some(
            device.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough {
                label: Some(label),
                entry_points: std::borrow::Cow::Borrowed(&entry_points),
                metallib: Some(bytes.into()),
                ..Default::default()
            }),
        )
    }
}
