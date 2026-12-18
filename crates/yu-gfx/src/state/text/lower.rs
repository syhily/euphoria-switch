use super::*;

impl GfxState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn lower_glyph_chain(
        &mut self,
        action: &ImageAction,
        source: &LayerId,
        target: Option<&LayerId>,
        explicit_target: bool,
        set: Option<&EngineValue>,
        sx: Option<f64>,
        sy: Option<f64>,
        x: Option<f64>,
        y: Option<f64>,
    ) -> bool {
        if action.is_scale() {
            if let (false, Some((w, h))) = (explicit_target, sx.zip(sy)) {
                if let Some(chain) = self.glyph_chains.get_mut(source) {
                    if w > 0.0 && h > 0.0 && w <= 4096.0 && h <= 4096.0 {
                        chain.width = w.round() as u32;
                        chain.height = h.round() as u32;
                        return true;
                    }
                }
            }
            let Some(t) = target else { return false };

            let Some((w, h)) = sx.zip(sy) else {
                return false;
            };

            if !(w > 0.0 && h > 0.0 && w <= 4096.0 && h <= 4096.0) {
                return false;
            }
            let Some(src) = self.nodes.get(source) else {
                return false;
            };
            let TextureRef::Asset(asset) = &src.layer.texture else {
                return false;
            };
            let empty = self.nodes.get(t).is_some_and(|n| {
                matches!(
                    n.layer.texture,
                    TextureRef::SolidBlack1x1 | TextureRef::None
                )
            });
            if !empty {
                return false;
            }
            self.glyph_chains.insert(
                t.clone(),
                GlyphChain {
                    asset: asset.clone(),
                    cell: None,
                    width: w.round() as u32,
                    height: h.round() as u32,
                    tint: None,
                    copy_id: None,
                    meido_seq: None,
                    merged: false,
                },
            );

            return false;
        }
        if action.is_meido() {
            let t = target.unwrap_or(source);
            if let Some(chain) = self.glyph_chains.get_mut(t) {
                chain.tint = set
                    .and_then(EngineValue::as_int)
                    .map(|v| (v as u32) & 0x00ff_ffff);
            }
            return false;
        }
        if matches!(action, ImageAction::Merge | ImageAction::Merge2) {
            let Some(t) = target else { return false };

            if t == source || !self.nodes.contains_key(t) {
                return false;
            }

            if let Some(TextureRef::Snapshot(id)) = self.layer(source).map(|l| &l.texture) {
                if self.frozen_pixels.get(id).is_some_and(|v| v.tinted_glyph) {
                    if self.layer(source).is_none_or(|l| l.alpha < 256)
                        || self.layer(t).is_none_or(|l| l.alpha < 256)
                    {
                        return false;
                    }
                    let Some(crate::FrozenSurface::Asset(asset)) = self.layer_surface(source)
                    else {
                        return false;
                    };
                    let glyph = crate::surface::glyph::ImageGlyph::from_tinted(asset.pixels());
                    let (x, y) = (
                        x.unwrap_or_default().round() as i64,
                        y.unwrap_or_default().round() as i64,
                    );
                    return self.draw_pixels(t, &glyph.at(x, y));
                }
            }
            if !self.glyph_chains.contains_key(source) {
                if let Some(chain) = self.derive_chain_from_layer_asset(source) {
                    self.glyph_chains.insert(source.clone(), chain);
                } else if matches!(
                    self.nodes.get(source).map(|n| &n.layer.texture),
                    Some(TextureRef::Snapshot(id)) if self.frozen_surface(*id).is_none()
                ) {
                    match self.derive_chain_from_copy(source) {
                        Ok(chain) => {
                            self.glyph_chains.insert(source.clone(), chain);
                        }
                        Err(reason) => {
                            if self.chain_diag_budget > 0 {
                                self.chain_diag_budget -= 1;
                                self.push_diag(
                                    "CGACT",
                                    error::recoverable(
                                        error::code::PERF,
                                        format!(
                                            "glyph chain derivation missed `{}`: {reason}",
                                            source.display()
                                        ),
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            let Some(chain) = self.glyph_chains.get(source).cloned() else {
                return false;
            };

            let src_alpha = self.nodes.get(source).map(|n| n.layer.alpha).unwrap_or(256);
            let dst_alpha = self.nodes.get(t).map(|n| n.layer.alpha).unwrap_or(256);
            if src_alpha < 256 || dst_alpha < 256 {
                return false;
            }
            let draw = TextDraw {
                target: t.clone(),
                bytes: Vec::new(),
                codec: self.current_text_codec(),
                x: x.map(|v| v.round() as i64).unwrap_or(0),
                y: y.map(|v| v.round() as i64).unwrap_or(0),
                style: self.style.clone(),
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
            if glyph_trace() {
                if let Some(image) = &draw.image {
                    self.push_diag(
                        "CGACT",
                        error::verbose(
                            error::code::TEXT_IMAGE_GLYPH,
                            format!(
                                "external glyph chain fallback: {} -> {} asset={} cell={:?} {}x{} tint={:?} at ({},{})",
                                source.display(),
                                t.display(),
                                String::from_utf8_lossy(&image.asset),
                                image.cell,
                                image.width,
                                image.height,
                                image.tint,
                                draw.x,
                                draw.y
                            ),
                        ),
                    );
                }
            }
            let painted = draw.image.as_ref().is_some_and(|image| {
                let Some(asset) = self.resident_assets.freeze(&image.asset) else {
                    return false;
                };
                let Some(glyph) = crate::surface::glyph::ImageGlyph::new(image, asset.pixels())
                else {
                    return false;
                };
                let paint = glyph.at(draw.x, draw.y);
                self.draw_pixels(t, &paint)
            });
            if !painted {
                self.push_text_draw(t, draw);
            }

            if let Some(chain) = self.glyph_chains.get_mut(source) {
                chain.merged = true;
            }
            return true;
        }

        if let Some(t) = target {
            self.glyph_chains.remove(t);
        } else {
            self.glyph_chains.remove(source);
        }
        false
    }
}
