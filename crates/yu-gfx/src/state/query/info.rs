use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::layer::Layer;
use crate::layer::LayerKind;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::state::GfxState;
use crate::state::TextureSampler;
use crate::state::query::display_key;

fn pixel_value(flag: &str, px: [u8; 4]) -> Value {
    let rgb = i64::from(px[2]) | (i64::from(px[1]) << 8) | (i64::from(px[0]) << 16);
    let result = match flag {
        "ONMOUSE2" => i64::from(px[3]),
        "ONMOUSE3" => i64::from((rgb as i32) | (i64::from(px[3]) as i32) << 24),
        _ => rgb,
    };
    Value::Int(result)
}

impl GfxState {
    pub fn query_info_with(
        &self,
        command: &str,
        args: &[ArgValue],
        sampler: Option<&mut dyn TextureSampler>,
    ) -> Result<Value, Diag> {
        match command {
            "CGINFO" => self.query_cginfo(args, sampler),
            "FONTINFO" => self.query_fontinfo(args),
            "WINDOWINFO" => self.query_windowinfo(args),
            "MENUINFO" => self.query_menuinfo(args),
            "YMVINFO" => self.query_ymvinfo(args),
            other => Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                format!("unknown INFO command `{other}`"),
            )),
        }
    }

    pub(crate) fn query_onmouse(
        &self,
        layer: &Layer,
        flag: &str,
        set: Option<i64>,
        set2: Option<i64>,
        sampler: &mut dyn TextureSampler,
    ) -> Result<Value, Diag> {
        if matches!(layer.kind, LayerKind::Group { .. }) {
            return Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                "CGINFO[ONMOUSE*] queries a layer group; groups have no single surface; not evidenced",
            ));
        }

        let snapshot = match &layer.texture {
            TextureRef::Snapshot(id) => Some(*id),
            _ => None,
        };
        let snapshot_file = snapshot
            .and_then(|id| self.snapshot_meta.get(&id))
            .and_then(|meta| meta.file.as_ref());
        let asset_snapshot = snapshot_file.is_some();
        let texture = match snapshot_file {
            Some(key) => TextureRef::Asset(std::sync::Arc::from(&key[..])),
            None => layer.texture.clone(),
        };
        let fill;
        let frozen = match &texture {
            TextureRef::Snapshot(id) => self.frozen_surface(*id),
            TextureRef::Asset(key) => {
                fill = self
                    .resident_assets
                    .freeze(key)
                    .map(crate::FrozenSurface::Asset)
                    .or_else(|| {
                        if !self.resident_assets.is_missing(key) {
                            return None;
                        }
                        crate::FrozenFill::new(SizeU32 { width: 1, height: 1 }, [128, 128, 128, 0])
                            .map(crate::FrozenSurface::Fill)
                    });
                fill.as_ref()
            }
            TextureRef::SolidBlack1x1 if layer.fill.is_some() => {
                fill = self.layer_surface(&layer.id);
                fill.as_ref()
            }
            _ => None,
        };
        let mut texture_size_slot: Option<Option<SizeU32>> = None;
        let mut get_texture_size = || -> Option<SizeU32> {
            if texture_size_slot.is_none() {
                texture_size_slot = Some(
                    frozen
                        .map(crate::FrozenSurface::size)
                        .or_else(|| sampler.size(&texture)),
                );
            }
            texture_size_slot.flatten()
        };

        let display = if let Some(id) = layer.display_rect {
            match self.snapshot_display_size(id) {
                Some(size) => Some(size),
                None => {
                    if self.snapshot_meta.get(&id).is_some_and(|meta| meta.file.is_some()) {
                        return Err(error::unimplemented(
                            error::code::INFO_ASSET_SIZE,
                            "CGINFO[ONMOUSE*/COLOR] source asset size of the COPY target snapshot was not injected",
                        ));
                    }
                    None
                }
            }
        } else {
            let mut d = layer.image_size().or_else(|| {
                snapshot
                    .and_then(|id| self.snapshot_meta.get(&id))
                    .and_then(|meta| meta.size)
            });
            if d.is_none() {
                let cached_asset_size = match &texture {
                    TextureRef::Asset(key) => self.asset_sizes.get(key.as_ref()).copied(),
                    _ => None,
                };
                d = cached_asset_size.or_else(&mut get_texture_size);
            }
            d
        };
        let Some(display) = display else {
            if matches!(texture, TextureRef::Asset(_)) {
                return Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    "CGINFO[ONMOUSE*/COLOR] layer size unknown (asset header not injected)",
                ));
            }
            return Ok(Value::Int(-1));
        };
        if display.width == 0 || display.height == 0 {
            return Ok(Value::Int(-1));
        }
        let (mut mx, mut my) = self.pointer;
        if let Some(v) = set {
            mx = v;
        }
        if let Some(v) = set2 {
            my = v;
        }

        let (x0, y0) = if flag == "COLOR" {
            (0, 0)
        } else {
            let win_w = i64::from(self.config.viewport.width);
            let win_h = i64::from(self.config.viewport.height);
            if mx < 0 || my < 0 || mx >= win_w || my >= win_h {
                return Ok(Value::Int(-1));
            }
            let mut ax = layer.transform.x.floor() as i64;
            let mut ay = layer.transform.y.floor() as i64;
            let mut cur = self.nodes.get(&layer.id).and_then(|n| n.parent.as_ref());
            while let Some(pid) = cur {
                let Some(parent) = self.nodes.get(pid) else {
                    break;
                };
                if parent.parent.is_none() {
                    break;
                }
                ax += parent.layer.transform.x.floor() as i64;
                ay += parent.layer.transform.y.floor() as i64;
                cur = parent.parent.as_ref();
            }
            (ax, ay)
        };
        let lx = mx - x0;
        let ly = my - y0;
        if lx < 0 || ly < 0 || lx >= i64::from(display.width) || ly >= i64::from(display.height) {
            return Ok(Value::Int(-1));
        }

        if self.layer_needs_catch_up(&layer.id)
            && let Some(texture) = self.processed_layer_pixels(&layer.id)
        {
            let tx = lx * i64::from(texture.width) / i64::from(display.width);
            let ty = ly * i64::from(texture.height) / i64::from(display.height);
            let px = u32::try_from(tx)
                .ok()
                .zip(u32::try_from(ty).ok())
                .and_then(|(tx, ty)| texture.pixel(tx, ty));
            return Ok(px.map_or(Value::Int(-1), |px| pixel_value(flag, px)));
        }

        let (tx, ty) = match (snapshot, asset_snapshot) {
            (Some(id), true) => {
                let (region, (ox, oy)) = self
                    .snapshot_meta
                    .get(&id)
                    .map_or((display, (0, 0)), |meta| (meta.size.unwrap_or(display), meta.origin));
                let tx = ox + lx * i64::from(region.width) / i64::from(display.width);
                let ty = oy + ly * i64::from(region.height) / i64::from(display.height);
                (tx, ty)
            }
            _ => match get_texture_size() {
                Some(size) if size.width > 0 && size.height > 0 => {
                    let tx = lx * i64::from(size.width) / i64::from(display.width);
                    let ty = ly * i64::from(size.height) / i64::from(display.height);
                    (tx, ty)
                }
                _ => (lx, ly),
            },
        };
        let sampled = match frozen {
            Some(surface) => surface.pixel(tx, ty),
            None => sampler
                .sample(&texture, tx, ty)
                .or_else(|| matches!(texture, TextureRef::Asset(_)).then_some([128, 128, 128, 0])),
        };
        let Some(px) = sampled else {
            return Ok(Value::Int(-1));
        };
        Ok(pixel_value(flag, px))
    }

    pub fn query_layer_size(&self, layer: &Layer, width: bool) -> Result<i64, Diag> {
        if let Some(s) = layer.group_size() {
            return Ok(i64::from(if width { s.width } else { s.height }));
        }
        if layer.is_group() {
            return Ok(0);
        }

        if let Some(id) = layer.display_rect {
            return match self.snapshot_display_size(id) {
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),
                None => {
                    if let Some(file) = self.snapshot_meta.get(&id).and_then(|meta| meta.file.as_ref()) {
                        Err(error::unimplemented(
                            error::code::INFO_ASSET_SIZE,
                            format!(
                                "source asset size of the COPY target snapshot not yet injected: {}",
                                String::from_utf8_lossy(file)
                            ),
                        ))
                    } else {
                        Ok(0)
                    }
                }
            };
        }
        if let Some(s) = layer.image_size() {
            return Ok(i64::from(if width { s.width } else { s.height }));
        }
        match &layer.texture {
            TextureRef::SolidBlack1x1 => Ok(1),
            TextureRef::None => Ok(0),
            TextureRef::Asset(key) => match self.asset_sizes.get(key.as_ref()) {
                Some(size) if size.width == 0 && size.height == 0 => Ok(1),
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),
                None => Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    format!(
                        "resource-map size not yet injected by the asset metadata provider (TODO DIV-GFX-024): {}",
                        String::from_utf8_lossy(key)
                    ),
                )),
            },
            TextureRef::Snapshot(id) => match self.snapshot_display_size(*id) {
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),

                None => Ok(0),
            },

            TextureRef::Movie { asset, .. } => match self.movie_metas.get(asset.as_ref()) {
                Some(info) => Ok(i64::from(if width { info.width } else { info.height })),
                None => Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    format!(
                        "movie metadata not yet injected (asset missing or not YSMV): {}",
                        display_key(asset)
                    ),
                )),
            },
            TextureRef::Offscreen(id) => {
                let Some(n) = self.nodes.get(id) else {
                    return Err(error::unimplemented(
                        error::code::INFO_MISSING,
                        format!("offscreen group `{}` does not exist", id.display()),
                    ));
                };
                let Some(s) = n.layer.group_size() else {
                    return Ok(0);
                };
                Ok(i64::from(if width { s.width } else { s.height }))
            }
        }
    }
}
