use crate::HoldKind;
use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::ImageAction;
use crate::state::GfxState;
use crate::state::text::GlyphChain;
use crate::text::TextDraw;

#[derive(Clone, Debug)]
pub(crate) struct GlyphChainOffsets {
    pub sx: Option<f64>,
    pub sy: Option<f64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

impl GfxState {
    pub(crate) fn lower_glyph_chain(
        &mut self,
        action: &ImageAction,
        source: &LayerId,
        target: Option<&LayerId>,
        explicit_target: bool,
        set: Option<&EngineValue>,
        params: GlyphChainOffsets,
    ) -> bool {
        let GlyphChainOffsets { sx, sy, x, y } = params;
        if action.is_scale() {
            if let (false, Some((w, h))) = (explicit_target, sx.zip(sy))
                && let Some(chain) = self.text.glyph_chains.get_mut(source)
                && w > 0.0
                && h > 0.0
                && w <= 4096.0
                && h <= 4096.0
            {
                chain.width = w.round() as u32;
                chain.height = h.round() as u32;
                return true;
            }
            let Some(t) = target else { return false };

            let Some((w, h)) = sx.zip(sy) else {
                return false;
            };

            if !(w > 0.0 && h > 0.0 && w <= 4096.0 && h <= 4096.0) {
                return false;
            }
            let Some(src) = self.tree.nodes.get(source) else {
                return false;
            };
            let TextureRef::Asset(asset) = &src.layer.texture else {
                return false;
            };
            let empty = self
                .tree
                .nodes
                .get(t)
                .is_some_and(|n| matches!(n.layer.texture, TextureRef::SolidBlack1x1 | TextureRef::None));
            if !empty {
                return false;
            }
            self.text.glyph_chains.insert(
                t.clone(),
                GlyphChain {
                    asset: asset.to_vec(),
                    cell: None,
                    width: w.round() as u32,
                    height: h.round() as u32,
                    tint: None,
                    merged: false,
                },
            );

            return false;
        }
        if action.is_meido() {
            let t = target.unwrap_or(source);
            if let Some(chain) = self.text.glyph_chains.get_mut(t) {
                chain.tint = set.and_then(EngineValue::as_int).map(|v| (v as u32) & 0x00ff_ffff);
            }
            return false;
        }
        if matches!(action, ImageAction::Merge | ImageAction::Merge2) {
            let Some(t) = target else { return false };

            if t == source || !self.tree.nodes.contains_key(t) {
                return false;
            }

            if let Some(TextureRef::Snapshot(id)) = self.tree.layer(source).map(|l| &l.texture)
                && self.surfaces.frozen_pixels.get(id).is_some_and(|v| v.tinted_glyph)
            {
                if self.tree.layer(source).is_none_or(|l| l.alpha < 256)
                    || self.tree.layer(t).is_none_or(|l| l.alpha < 256)
                {
                    return false;
                }
                let Some(crate::FrozenSurface::Asset(asset)) = self.layer_surface(source) else {
                    return false;
                };
                let glyph = crate::surface::glyph::ImageGlyph::from_tinted(asset.pixels());
                let (x, y) = (
                    x.unwrap_or_default().round() as i64,
                    y.unwrap_or_default().round() as i64,
                );
                return self.draw_pixels(t, &glyph.at(x, y));
            }
            if !self.text.glyph_chains.contains_key(source)
                && matches!(
                    self.tree.nodes.get(source).map(|n| &n.layer.texture),
                    Some(TextureRef::Snapshot(id)) if self.surfaces.frozen_surface(*id).is_none()
                )
            {
                match self.derive_chain_from_copy(source) {
                    Ok(chain) => {
                        self.text.glyph_chains.insert(source.clone(), chain);
                    }
                    Err(reason) => {
                        if self.text.chain_diag_budget > 0 {
                            self.text.chain_diag_budget -= 1;
                            self.push_diag(
                                "CGACT",
                                error::recoverable(
                                    error::code::PERF,
                                    format!("glyph chain derivation missed `{}`: {reason}", source.display()),
                                ),
                            );
                        }
                    }
                }
            }
            let Some(chain) = self.text.glyph_chains.get(source).cloned() else {
                return false;
            };

            let src_alpha = self.tree.nodes.get(source).map_or(256, |n| n.layer.alpha);
            let dst_alpha = self.tree.nodes.get(t).map_or(256, |n| n.layer.alpha);
            if src_alpha < 256 || dst_alpha < 256 {
                return false;
            }
            let draw = TextDraw {
                target: t.clone(),
                bytes: Vec::new(),
                x: x.map_or(0, |v| v.round() as i64),
                y: y.map_or(0, |v| v.round() as i64),
                style: self.text.style.clone(),
                set: 0,
                bno: None,
                image: Some(crate::text::TextImage {
                    asset: chain.asset,
                    cell: chain.cell,
                    width: chain.width,
                    height: chain.height,
                    tint: chain.tint,
                }),
            };
            let painted = draw.image.as_ref().is_some_and(|image| {
                let Some(asset) = self.assets.resident_assets.freeze(&image.asset, HoldKind::LiveSurface) else {
                    return false;
                };
                let Some(glyph) = crate::surface::glyph::ImageGlyph::new(image, asset.pixels()) else {
                    return false;
                };
                let paint = glyph.at(draw.x, draw.y);
                self.draw_text_pixels(t, Some(&draw), &paint)
            });
            if !painted {
                self.push_text_draw(t, draw);
            }

            if let Some(chain) = self.text.glyph_chains.get_mut(source) {
                chain.merged = true;
            }
            return true;
        }

        if let Some(t) = target {
            self.text.glyph_chains.remove(t);
        } else {
            self.text.glyph_chains.remove(source);
        }
        false
    }
}
