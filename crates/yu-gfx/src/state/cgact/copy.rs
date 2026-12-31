use std::rc::Rc;

use crate::error;
use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::CopyKind;
use crate::op::CopyOp;
use crate::op::CopyRegion;
use crate::op::CopySource;
use crate::op::CopyTiming;
use crate::op::OpStatus;
use crate::state::FrozenVersion;
use crate::state::GfxState;
use crate::state::SnapshotMeta;
use crate::state::cg::snapshot_region_display;
use crate::state::resident::copy_op;
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;

#[derive(Clone, Debug)]
pub struct CopyOffsetPair {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,
}

struct SnapshotGeometry<'a> {
    blank_if_source_missing: bool,
    blank_size: Option<SizeU32>,
    copy_id: CopyId,
    region: CopyRegion,
    source: &'a LayerId,
    source_is_group: bool,
    source_missing: bool,
}

impl GfxState {
    pub fn cgact_copy(&mut self, kind: CopyKind, source: &LayerId, dest: &LayerId, params: CopyOffsetPair) {
        let CopyOffsetPair { x, y, x2, y2 } = params;
        if let Some(node) = self.nodes.get(source) {
            let flag = self.layer_pixel_alpha(&node.layer);
            if flag {
                let layer = Rc::make_mut(&mut self.nodes.get_mut(source).expect("source node").layer);
                layer.alpha_aware = true;
            }
        }
        let source_missing = !self.nodes.contains_key(source);
        let source_is_group = self.nodes.get(source).is_some_and(|n| n.layer.is_group());
        let blank_if_source_missing = kind == CopyKind::Copy2
            && !source_is_group
            && source != dest
            && x.is_none()
            && y.is_none()
            && x2.is_none()
            && y2.is_none()
            && self.copy_target_is_clear(dest);
        if source_missing {
            if !blank_if_source_missing {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("copy source `{}` does not exist", source.display()),
                    ),
                );
                return;
            }

            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::LAYER_MISSING,
                    format!(
                        "copy source `{}` does not exist: keeping the cleared target's transparent result",
                        source.display()
                    ),
                ),
            );
        }

        let source_is_screen = source_is_group && self.is_main_group(source);
        let texture_copy = matches!(kind, CopyKind::TexCopy);
        let region = if x.is_some() || y.is_some() || x2.is_some() || y2.is_some() {
            CopyRegion::Partial {
                x: x.map(|v| v.round() as i64),
                y: y.map(|v| v.round() as i64),
                x2: x2.map(|v| v.round() as i64),
                y2: y2.map(|v| v.round() as i64),
            }
        } else {
            CopyRegion::Full
        };
        let sheet = if !texture_copy
            && !source_is_group
            && source != dest
            && region.is_glyph_cell()
            && !self.nodes.get(dest).is_some_and(|n| n.layer.is_group())
        {
            match self.freeze_glyph_input(source, region) {
                Ok(surface) => surface,
                Err(()) => {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::COPY_SOURCE_GONE,
                            format!(
                                "could not freeze glyph sheet `{}` for `{}`",
                                source.display(),
                                dest.display()
                            ),
                        ),
                    );
                    return;
                }
            }
        } else {
            None
        };
        let blank_size = if source_missing && blank_if_source_missing {
            self.nodes.get(dest).and_then(|node| {
                let width = u32::try_from(self.query_layer_size(&node.layer, true).ok()?).ok()?;
                let height = u32::try_from(self.query_layer_size(&node.layer, false).ok()?).ok()?;
                (width > 0 && height > 0).then_some(SizeU32 { width, height })
            })
        } else {
            None
        };
        let mut copy_command = None;
        let frozen = if texture_copy {
            None
        } else if source_missing {
            blank_size.and_then(|size| crate::FrozenFill::new(size, [0; 4]).map(crate::FrozenSurface::Fill))
        } else if source_is_group {
            self.freeze_composite(source, region)
        } else {
            sheet
                .or_else(|| self.layer_surface(source))
                .or_else(|| self.freeze_cold_copy_input(source))
                .and_then(|surface| {
                    let (display, _) = snapshot_region_display(surface.size(), region)?;
                    let command = self.surface_command(
                        dest,
                        crate::surface::command::SurfaceOp::Copy { region, display },
                        Some(source),
                    );
                    copy_command = Some(command.clone());
                    let inputs = [SurfaceInput::Surface(Rc::new(surface.clone()))];
                    match self.execute_surface(&command, &inputs) {
                        SurfaceOutcome::Gpu(gpu) => Some((*gpu.surface).clone()),
                        SurfaceOutcome::Cpu => Some(surface.copy_region(region, display)),
                    }
                })
        };
        if !self.nodes.contains_key(dest) && !self.create_cgact_target(dest, TextureRef::None, None) {
            return;
        }
        if self.nodes.get(dest).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    "copy target is a layer group: copy-to-composite-texture semantics are not evidenced",
                ),
            );
            return;
        }

        let copy_id = CopyId(self.next_copy());
        let seq = self.next_texture_seq();
        if !texture_copy {
            self.reclaim_glyph_chain(dest);
            if let Some(surface) = frozen {
                self.glyph_chains.remove(dest);
                self.prune_rebound_image_ops(dest, false);
                let command = copy_command
                    .unwrap_or_else(|| self.surface_command(dest, copy_op(region, surface.size()), Some(source)));
                self.publish_surface(command, copy_id, Rc::new(surface.clone()));
                self.frozen_pixels.insert(
                    copy_id,
                    FrozenVersion {
                        owner: dest.clone(),
                        surface,
                        tinted_glyph: false,
                    },
                );
                self.bind_copy(kind, source, dest, copy_id, OpStatus::Executable);
                if self.copy_dest_counts.contains_key(dest) {
                    self.prune_copy_log(|op| &op.dest == dest);
                }
                return;
            }
            if let Some(mut chain) = self.glyph_cell_candidate(source, dest, x, y, x2, y2) {
                chain.copy_id = Some(copy_id);
                self.glyph_chains.insert(dest.clone(), chain);
            } else {
                self.glyph_chains.remove(dest);
            }
        }

        let screen_snapshot = if !texture_copy && source_is_screen {
            self.capture_screen_snapshot()
        } else {
            None
        };
        let source_texture = if source_is_group {
            None
        } else if source_missing {
            Some(TextureRef::None)
        } else {
            self.nodes
                .get(source)
                .map(|n| n.layer.texture.clone())
                .filter(|t| !matches!(t, TextureRef::None))
        };

        let texts = if source_is_group {
            Vec::new()
        } else {
            self.text_draws
                .get(source)
                .map_or_default(|t| t.draws.iter().cloned().collect())
        };
        if !texture_copy {
            self.prune_rebound_image_ops(dest, false);
        }

        let status = match kind {
            CopyKind::Copy | CopyKind::Copy2 => OpStatus::Executable,
            CopyKind::TexCopy => OpStatus::Unimplemented("gfx.copy.texcopy.unsupported"),
        };

        let dest_texture_before = self.nodes.get(dest).map(|n| n.layer.texture.clone());

        self.push_copy_log(CopyOp {
            seq,
            id: copy_id,
            kind,
            source: if source_is_screen {
                CopySource::Screen(source.clone())
            } else if source_is_group {
                CopySource::Group(source.clone())
            } else {
                CopySource::Layer(source.clone())
            },
            source_texture,
            dest_texture_before,
            blank_if_source_missing,
            texts,
            dest: dest.clone(),
            region,
            timing: CopyTiming::CommandCurrent,
            status,
        });
        if texture_copy {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::COPY_UNSUPPORTED,
                    "TEXCOPY is a multi-part tile paste; pixels are not produced, so the target layer keeps its texture and keeps drawing",
                ),
            );
            return;
        }
        if let Some(snapshot) = screen_snapshot {
            self.last_screen_capture = Some((snapshot.contract_key, Rc::clone(&snapshot)));
            self.screen_snapshots.insert(copy_id, snapshot);
            self.snapshot_layers_rev = self.snapshot_layers_rev.wrapping_add(1);
        }
        let geometry = SnapshotGeometry {
            blank_if_source_missing,
            blank_size,
            copy_id,
            region,
            source,
            source_is_group,
            source_missing,
        };
        self.record_snapshot_geometry(&geometry);

        self.bind_copy(kind, source, dest, copy_id, status);
        self.prune_replaced_copy(dest, copy_id);
    }
}

impl GfxState {
    fn record_snapshot_geometry(&mut self, g: &SnapshotGeometry<'_>) {
        let blank_if_source_missing = &g.blank_if_source_missing;
        let blank_size = &g.blank_size;
        let copy_id = &g.copy_id;
        let region = &g.region;
        let source = g.source;
        let source_is_group = &g.source_is_group;
        let source_missing = &g.source_missing;
        let mut snap_size = None;
        let mut snap_file = None;
        let mut snap_source = None;
        if *source_is_group {
            snap_size = self.nodes.get(source).map(|n| self.set_canvas_size(source, &n.layer));
        } else if let Some(src_node) = self.nodes.get(source) {
            snap_size = match &src_node.layer.texture {
                TextureRef::Asset(key) => {
                    snap_file = Some(key.clone());
                    self.asset_sizes.get(key.as_ref()).copied()
                }
                TextureRef::Snapshot(id) => {
                    snap_source = Some(*id);
                    self.snapshot_display_size(*id)
                }
                TextureRef::Offscreen(id) => self.nodes.get(id).and_then(|n| n.layer.group_size()),
                TextureRef::Movie { asset, .. } => self.movie_metas.get(asset.as_ref()).map(|m| SizeU32 {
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
        let meta = self.snapshot_meta.entry(*copy_id).or_insert_with(|| SnapshotMeta {
            size: None,
            origin: (0, 0),
            file: None,
            source: None,
            region: CopyRegion::Full,
        });
        if let Some(size) = snap_size {
            meta.size = Some(size);
        }
        if let Some(origin) = snap_origin {
            meta.origin = origin;
        }
        meta.region = *region;
        if let Some(source) = snap_source {
            meta.source = Some(source);
        }
        if let Some(file) = snap_file {
            meta.file = Some(file);
        }
    }
}
