use crate::core::texture::AssetResidency;
use crate::core::texture::PrefetchStats;
use crate::wgpu::WgpuRenderer;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResidencyStats {
    pub asset: AssetResidency,

    pub prefetch: PrefetchStats,

    pub idle_hits: u64,

    pub idle_misses: u64,

    pub sink_pool_created: u64,

    pub sink_pool_reused: u64,

    pub sink_pooled: usize,

    pub sink_pooled_bytes: usize,

    pub glyph_sheet_hits: u64,

    pub glyph_sheet_decompressions: u64,

    pub glyph_sheet_blocks: usize,

    pub atlas_hits: u64,

    pub atlas_uploads: u64,

    pub atlas_entries: usize,
}

impl WgpuRenderer {
    #[must_use]
    pub fn residency_stats(&self) -> ResidencyStats {
        let (idle_hits, idle_misses) = self.gpu.gpu_textures.idle_stats();
        let (glyph_sheet_hits, glyph_sheet_decompressions, glyph_sheet_blocks) = self.text.borrow().glyph_sheet_stats();
        let (atlas_hits, atlas_uploads, atlas_entries) = self.text_gpu.borrow().atlas_stats();
        let sink = self.surface_sink.as_ref().map(|shared| {
            let shared = shared.borrow();
            (shared.pool_created, shared.pool_reused, shared.surfaces.stats())
        });
        ResidencyStats {
            asset: self.textures.asset_residency(),
            prefetch: self.textures.prefetch_stats(),
            idle_hits,
            idle_misses,
            sink_pool_created: sink.as_ref().map_or(0, |(created, _, _)| *created),
            sink_pool_reused: sink.as_ref().map_or(0, |(_, reused, _)| *reused),
            sink_pooled: sink.as_ref().map_or(0, |(_, _, stats)| stats.pooled),
            sink_pooled_bytes: sink.as_ref().map_or(0, |(_, _, stats)| stats.pooled_bytes),
            glyph_sheet_hits,
            glyph_sheet_decompressions,
            glyph_sheet_blocks,
            atlas_hits,
            atlas_uploads,
            atlas_entries,
        }
    }

    pub fn set_prefetch_budget_bytes(&mut self, bytes: usize) {
        self.textures.set_prefetch_budget_bytes(bytes);
    }
}
