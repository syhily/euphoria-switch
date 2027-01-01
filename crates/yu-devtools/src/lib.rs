pub mod unpack;

use std::io::Write;

pub fn create_game_engine(
    data_root: &std::path::Path,
    save_root: &std::path::Path,
) -> Result<yu_engine::engine::Engine, String> {
    let context = yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default())
        .map_err(|diag| diag.to_string())?;
    let config = yu_host::EngineFactoryConfig {
        font_bytes: bundled_font_bytes(),
        gpu_context: Some(context),
        ..Default::default()
    };
    yu_host::create_engine_configured(data_root, save_root, yu_engine::local_now(), &config)
}

pub fn bundled_font_bytes() -> Vec<std::sync::Arc<Vec<u8>>> {
    vec![std::sync::Arc::new(
        include_bytes!("../../../localization/fonts/MiSans.ttf").to_vec(),
    )]
}

pub(crate) fn line(message: impl AsRef<str>) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", message.as_ref());
    let _ = out.flush();
}
