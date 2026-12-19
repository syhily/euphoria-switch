use super::CopyId;
use super::CopyRegion;
use super::GfxState;
use super::LayerId;
use super::SizeU32;
use super::TextureRef;
use super::snapshot_region_display;
impl GfxState {
    pub(crate) fn record_snapshot_geometry(
        &mut self,
        blank_if_source_missing: &bool,
        blank_size: &Option<SizeU32>,
        copy_id: &CopyId,
        region: &CopyRegion,
        source: &LayerId,
        source_is_group: &bool,
        source_missing: &bool,
    ) -> () {
        let mut snap_size = None;
        let mut snap_file = None;
        let mut snap_source = None;
        if *source_is_group {
            snap_size = self.nodes.get(source).map(|n| self.set_canvas_size(source, &n.layer));
        } else if let Some(src_node) = self.nodes.get(source) {
            snap_size = match &src_node.layer.texture {
                TextureRef::Asset(key) => {
                    snap_file = Some(key.clone());
                    self.asset_sizes.get(key).copied()
                }
                TextureRef::Snapshot(id) => {
                    snap_source = Some(*id);
                    self.snapshot_display_size(*id)
                }
                TextureRef::Offscreen(id) => self.nodes.get(id).and_then(|n| n.layer.group_size()),
                TextureRef::Movie { asset, .. } => self.movie_metas.get(asset).map(|m| SizeU32 {
                    width: m.width,
                    height: m.height,
                }),
                TextureRef::None | TextureRef::SolidBlack1x1 => src_node.layer.image_size().or_else(|| {
                    matches!(src_node.layer.texture, TextureRef::SolidBlack1x1)
                        .then_some(SizeU32 { width: 1, height: 1 })
                }),
            };
        }
        if *source_missing && *blank_if_source_missing {
            snap_size = *blank_size;
        }
        let mut snap_origin = None;
        if let Some(size) = snap_size {
            match snapshot_region_display(size, *region) {
                Some((display, origin)) => {
                    snap_size = Some(display);
                    snap_origin = origin;
                }
                None => snap_size = None,
            }
        }
        if let Some(size) = snap_size {
            self.snapshot_sizes.insert(*copy_id, size);
        }
        if let Some(origin) = snap_origin {
            self.snapshot_origins.insert(*copy_id, origin);
        }
        self.snapshot_regions.insert(*copy_id, *region);
        if let Some(source) = snap_source {
            self.snapshot_sources.insert(*copy_id, source);
        }
        if let Some(file) = snap_file {
            self.snapshot_files.insert(*copy_id, file);
        }
    }
}
