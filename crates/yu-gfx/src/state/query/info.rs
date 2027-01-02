use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::HoldKind;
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
        &mut self,
        command: &str,
        args: &[ArgValue],
        sampler: Option<&mut dyn TextureSampler>,
    ) -> Result<Value, Diag> {
        let value = match command {
            "CGINFO" => self.query_cginfo(args, sampler),
            "FONTINFO" => self.query_fontinfo(args),
            "WINDOWINFO" => self.query_windowinfo(args),
            "MENUINFO" => self.query_menuinfo(args),
            "YMVINFO" => self.query_ymvinfo(args),
            other => Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                format!("unknown INFO command `{other}`"),
            )),
        };
        if let Some(diag) = crate::surface::composite::take_readback_failure() {
            return Err(diag);
        }
        value
    }

    pub(crate) fn query_onmouse(
        &mut self,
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

        let texture = layer.texture.clone();
        let mut fill: Option<crate::FrozenSurface> = None;
        let display = {
            let frozen = self.onmouse_frozen(layer, &texture, &mut fill);
            let texture_size = frozen
                .map(crate::FrozenSurface::size)
                .or_else(|| sampler.size(&texture));
            if let Some(id) = layer.display_rect {
                self.snapshot_display_size(id)
            } else {
                let cached_asset_size = match &texture {
                    TextureRef::Asset(key) => self.assets.asset_sizes.get(key.as_ref()).copied(),
                    _ => None,
                };
                layer.image_size().or(cached_asset_size).or(texture_size)
            }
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
        let (mut mx, mut my) = self.pointer_state.pointer;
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
            let mut cur = self.tree.nodes.get(&layer.id).and_then(|n| n.parent.as_ref());
            while let Some(pid) = cur {
                let Some(parent) = self.tree.nodes.get(pid) else {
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

        let pending = self.layer_needs_catch_up(&layer.id);
        if pending && let Some(texture) = self.processed_layer_pixels(&layer.id) {
            let tx = lx * i64::from(texture.get().width) / i64::from(display.width);
            let ty = ly * i64::from(texture.get().height) / i64::from(display.height);
            let px = u32::try_from(tx)
                .ok()
                .zip(u32::try_from(ty).ok())
                .and_then(|(tx, ty)| texture.get().pixel(tx, ty));
            return Ok(px.map_or(Value::Int(-1), |px| pixel_value(flag, px)));
        }

        let frozen = self.onmouse_frozen(layer, &texture, &mut fill);
        let (tx, ty) = match frozen.map(crate::FrozenSurface::size) {
            Some(size) if size.width > 0 && size.height > 0 => {
                let tx = lx * i64::from(size.width) / i64::from(display.width);
                let ty = ly * i64::from(size.height) / i64::from(display.height);
                (tx, ty)
            }
            _ => (lx, ly),
        };
        let sampled = match frozen {
            Some(surface) => match surface.read_pixel(tx, ty) {
                Some(Ok(px)) => Some(px),
                Some(Err(diag)) => {
                    crate::surface::composite::note_readback_failure(diag);
                    None
                }
                None => surface.pixel(tx, ty),
            },
            None => sampler
                .sample(&texture, tx, ty)
                .or_else(|| matches!(texture, TextureRef::Asset(_)).then_some([128, 128, 128, 0])),
        };
        let Some(px) = sampled else {
            return Ok(Value::Int(-1));
        };
        Ok(pixel_value(flag, px))
    }

    fn onmouse_frozen<'a>(
        &'a self,
        layer: &Layer,
        texture: &TextureRef,
        fill: &'a mut Option<crate::FrozenSurface>,
    ) -> Option<&'a crate::FrozenSurface> {
        match texture {
            TextureRef::Snapshot(id) => self.surfaces.frozen_surface(*id),
            TextureRef::Asset(key) => {
                *fill = self
                    .assets
                    .resident_assets
                    .freeze(key, HoldKind::Readback)
                    .map(crate::FrozenSurface::Asset)
                    .or_else(|| {
                        if !self.assets.resident_assets.is_missing(key) {
                            return None;
                        }
                        crate::FrozenFill::new(SizeU32 { width: 1, height: 1 }, [128, 128, 128, 0])
                            .map(crate::FrozenSurface::Fill)
                    });
                fill.as_ref()
            }
            TextureRef::SolidBlack1x1 if layer.fill.is_some() => {
                *fill = self.layer_surface(&layer.id);
                fill.as_ref()
            }
            _ => None,
        }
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
                None => Ok(0),
            };
        }
        if let Some(s) = layer.image_size() {
            return Ok(i64::from(if width { s.width } else { s.height }));
        }
        match &layer.texture {
            TextureRef::SolidBlack1x1 => Ok(1),
            TextureRef::None => Ok(0),
            TextureRef::Asset(key) => match self.assets.asset_sizes.get(key.as_ref()) {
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

            TextureRef::Movie { asset, .. } => match self.assets.movie_metas.get(asset.as_ref()) {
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
                let Some(n) = self.tree.nodes.get(id) else {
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
