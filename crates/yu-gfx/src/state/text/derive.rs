use crate::CopyRegion;
use crate::TextureRef;
use crate::layer::LayerId;
use crate::op::CopyKind;
use crate::op::CopySource;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::text::GlyphChain;

impl GfxState {
    pub(crate) fn derive_chain_from_layer_asset(&self, source: &LayerId) -> Option<GlyphChain> {
        let node = self.nodes.get(source)?;
        if node.layer.is_group() {
            return None;
        }
        let TextureRef::Asset(key) = &node.layer.texture else {
            return None;
        };
        let tail = self.layer_tail.get(source);
        if tail.is_some_and(|tail| tail.last_non_meido_seq > 0) {
            return None;
        }
        let (meido_seq, tint) = match tail.and_then(|tail| tail.last_meido) {
            Some((seq, tint)) => (Some(seq), tint),

            None => return None,
        };
        Some(GlyphChain {
            asset: key.to_vec(),
            cell: None,
            width: 0,
            height: 0,
            tint,
            copy_id: None,
            meido_seq,
            merged: false,
        })
    }

    pub(crate) fn derive_chain_from_copy(&self, dest: &LayerId) -> Result<GlyphChain, &'static str> {
        let node = self.nodes.get(dest).ok_or("dest missing")?;
        if node.layer.is_group() {
            return Err("dest is group");
        }
        let TextureRef::Snapshot(copy_id) = node.layer.texture else {
            return Err("dest texture not snapshot");
        };
        let copy = self.lookup_copy(copy_id).ok_or("producer missing")?;
        if copy.status != OpStatus::Executable {
            return Err("copy not executable");
        }
        if &copy.dest != dest {
            return Err("copy dest mismatch");
        }
        if !matches!(copy.kind, CopyKind::Copy | CopyKind::Copy2) {
            return Err("copy kind");
        }
        if !copy.texts.is_empty() {
            return Err("copy froze texts");
        }
        if !matches!(copy.source, CopySource::Layer(_)) {
            return Err("copy source not layer");
        }
        if self
            .layer_tail
            .get(dest)
            .is_some_and(|tail| tail.last_non_meido_seq > copy.seq)
        {
            return Err("later non-meido write");
        }

        let (asset, cell, width, height) = match (copy.source_texture.as_ref(), &copy.region) {
            (Some(TextureRef::Asset(key)), CopyRegion::Full) => {
                let size = self
                    .snapshot_meta
                    .get(&copy_id)
                    .and_then(|meta| meta.size)
                    .or_else(|| self.asset_sizes.get(key.as_ref()).copied());
                match size {
                    Some(size) => (key.to_vec(), None, size.width, size.height),
                    None => (key.to_vec(), None, 0, 0),
                }
            }
            (Some(TextureRef::Asset(key)), CopyRegion::Partial { x, y, x2, y2 }) => {
                let (cx, cy) = (x.unwrap_or(0), y.unwrap_or(0));
                let (cx2, cy2) = (x2.unwrap_or(cx), y2.unwrap_or(cy));
                if cx < 0 || cy < 0 || cx2 < cx || cy2 < cy {
                    return Err("region invalid");
                }
                let (cw, ch) = ((cx2 - cx + 1) as u32, (cy2 - cy + 1) as u32);
                if cw == 0 || ch == 0 || cw > 4096 || ch > 4096 {
                    return Err("region out of range");
                }
                (key.to_vec(), Some((cx as u32, cy as u32, cw, ch)), cw, ch)
            }
            (Some(TextureRef::Snapshot(parent)), CopyRegion::Full) => {
                let parent_meta = self.snapshot_meta.get(parent);
                let key = parent_meta
                    .and_then(|meta| meta.file.as_ref())
                    .ok_or("snapshot source not a single asset")?
                    .to_vec();
                let size = self.snapshot_display_size(*parent).ok_or("snapshot size unknown")?;
                let (ox, oy) = parent_meta.map_or((0, 0), |meta| meta.origin);
                if ox < 0 || oy < 0 || size.width == 0 || size.height == 0 {
                    return Err("snapshot region invalid");
                }
                (
                    key,
                    Some((ox as u32, oy as u32, size.width, size.height)),
                    size.width,
                    size.height,
                )
            }
            (Some(TextureRef::Snapshot(_)), _) => return Err("snapshot source with region"),
            _ => return Err("source texture not asset"),
        };

        if cell.is_some() && (width == 0 || height == 0) {
            return Err("zero size");
        }
        let (meido_seq, tint) = match self.layer_tail.get(dest).and_then(|tail| tail.last_meido) {
            Some((seq, tint)) if seq > copy.seq => (Some(seq), tint),
            _ => (None, None),
        };
        Ok(GlyphChain {
            asset,
            cell,
            width,
            height,
            tint,
            copy_id: Some(copy_id),
            meido_seq,
            merged: false,
        })
    }
}
