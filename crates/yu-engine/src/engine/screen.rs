use std::sync::Arc;

use yu_render::core::Surface;
use yu_render::core::png;

use crate::CliResult;
use crate::Failure;
use crate::engine::Engine;
use crate::engine::Renderer;
impl Engine {
    pub fn last_surface(&self) -> Option<&Surface> {
        self.last_surface.as_deref()
    }

    #[must_use]
    pub fn last_surface_shared(&self) -> Option<Arc<Surface>> {
        self.last_surface.as_ref().map(Arc::clone)
    }

    pub fn start_audio_capture(&self, samples: usize) {
        if let Some(sound) = &self.sound {
            if let Ok(state) = sound.lock() {
                let _ = state.start_debug_capture(samples);
            }
        }
    }

    #[must_use]
    pub fn take_audio_capture(&self) -> Option<Vec<f32>> {
        self.sound
            .as_ref()
            .and_then(|sound| sound.lock().ok().and_then(|state| state.take_debug_capture()))
    }

    pub fn write_png(&self, path: &std::path::Path) -> CliResult<usize> {
        let surface = self
            .last_surface
            .as_deref()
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

    pub fn dump_layers(&mut self, dir: &std::path::Path, filter: &str) -> CliResult<usize> {
        let out_dir = dir.join("layers");
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| Failure::runtime(format!("failed to create {}: {e}", out_dir.display())))?;
        let mut failures: Vec<String> = Vec::new();
        let count = {
            let Renderer::Wgpu { renderer, .. } = &mut self.renderer else {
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

    pub fn sprite_surface_sizes(&self) -> Vec<(String, u32, u32)> {
        let Renderer::Wgpu { renderer, .. } = &self.renderer else {
            return Vec::new();
        };
        renderer
            .materialized_layer_sizes()
            .into_iter()
            .filter(|(name, _, _)| name.contains("SPL"))
            .collect()
    }

    pub fn render_resource_snapshot(&self) -> Option<String> {
        match &self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer.resource_snapshot()),
            Renderer::Soft(_) => None,
        }
    }

    pub fn snapshot_count(&self) -> Option<usize> {
        self.gpu_resource_counts().map(|(_, _, snapshots)| snapshots)
    }

    pub fn screen_handle(&self) -> Option<(u64, u32, u32)> {
        self.last_screen
    }

    pub fn screen_texture(&self) -> Option<(u64, u32, u32, &wgpu::Texture)> {
        match &self.renderer {
            Renderer::Wgpu { renderer, .. } => {
                let (id, w, h, texture) = renderer.screen_target()?;
                Some((id, w, h, texture))
            }
            Renderer::Soft(_) => None,
        }
    }

    pub fn refresh_screen_surface(&mut self) -> CliResult<()> {
        let fresh = match &mut self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(
                renderer
                    .read_screen_now()
                    .map_err(|d| Failure::runtime(format!("screen readback failed: {d}")))?,
            ),
            Renderer::Soft(_) => None,
        };
        if let Some(surface) = fresh {
            self.last_surface = Some(Arc::new(surface));
        }
        Ok(())
    }
}
