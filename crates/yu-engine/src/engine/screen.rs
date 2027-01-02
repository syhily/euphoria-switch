use yu_render::core::png;

use crate::CliResult;
use crate::Failure;
use crate::engine::Engine;

impl Engine {
    pub fn write_png(&mut self, path: &std::path::Path) -> CliResult<usize> {
        let read = self
            .wgpu_renderer_mut()
            .map(yu_render::wgpu::WgpuRenderer::read_screen_now);
        let read = match read {
            Some(Ok(surface)) => Some(surface),
            Some(Err(diag)) => return Err(Failure::runtime(format!("screen read failed: {diag}"))),
            None => None,
        };
        let read = read.as_ref();
        let surface = read
            .or(self.render.last_surface.as_deref())
            .ok_or_else(|| Failure::runtime("no frame to write"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| Failure::runtime(format!("failed to create {}: {e}", parent.display())))?;
        }
        let bytes = png::png_bytes(surface).map_err(|e| Failure::runtime(format!("PNG encode failed: {e}")))?;
        std::fs::write(path, &bytes)
            .map_err(|e| Failure::runtime(format!("failed to write {}: {e}", path.display())))?;
        Ok(bytes.len())
    }

    #[cfg(feature = "wgpu-backend")]
    pub fn dump_layers(&mut self, dir: &std::path::Path, filter: &str) -> CliResult<usize> {
        let out_dir = dir.join("layers");
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| Failure::runtime(format!("failed to create {}: {e}", out_dir.display())))?;
        let mut failures: Vec<String> = Vec::new();
        let count = {
            let Some(renderer) = self.render.renderer.as_wgpu_mut() else {
                return Err(Failure::runtime("layer export supports the wgpu backend only"));
            };
            renderer
                .dump_layers(filter, |name, surface| {
                    let safe: String = name
                        .chars()
                        .map(|c| match c {
                            '/' | ':' | '\\' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                            other => other,
                        })
                        .collect();
                    let path = out_dir.join(format!("{safe}.png"));
                    if let Err(error) = yu_render::core::png::write_png(&path, surface) {
                        failures.push(format!("{}: {error}", path.display()));
                    }
                })
                .map_err(|d| Failure::runtime(format!("layer readback failed: {d}")))?
        };
        if let Some(first) = failures.first() {
            return Err(Failure::runtime(format!(
                "{} layers failed to write (first: {first})",
                failures.len()
            )));
        }
        Ok(count)
    }
}
