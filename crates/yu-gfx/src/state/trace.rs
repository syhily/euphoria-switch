mod op_log;
mod snapshot;

use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::LayerKind;
use crate::TextureRef;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::SizeU32;
use crate::state::GfxState;
use crate::state::cg::buffer_sha256_hex;

impl GfxState {
    #[must_use]
    pub fn snapshot_meta_len(&self) -> (usize, usize) {
        (self.snapshot_sizes.len(), self.snapshot_files.len())
    }

    pub fn trace_layer_size(&self, id: &LayerId, layer: &Layer) -> SizeU32 {
        if layer.is_group() {
            return self.set_canvas_size(id, layer);
        }
        if let (Ok(width), Ok(height)) = (self.query_layer_size(layer, true), self.query_layer_size(layer, false)) {
            if width > 0 || height > 0 {
                return SizeU32 {
                    width: u32::try_from(width).unwrap_or(0),
                    height: u32::try_from(height).unwrap_or(0),
                };
            }
        }
        match &layer.texture {
            TextureRef::Asset(key) => self
                .resident_assets
                .freeze(key)
                .map(|asset| crate::FrozenSurface::Asset(asset).size()),
            _ => None,
        }
        .or_else(|| layer.image_size())
        .unwrap_or(SizeU32 { width: 1, height: 1 })
    }

    pub fn trace_snapshot(&self) -> String {
        let mut out = String::from("{\"kind\":\"gfx_snapshot\",\"layers\":[");
        self.trace_layers_into(&mut out);
        out.push_str("]}");
        out
    }

    pub(crate) fn trace_layers_into(&self, out: &mut String) {
        let mut ids: Vec<&LayerId> = self.nodes.keys().collect();
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        for (i, id) in ids.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            self.trace_row_into(id, out);
        }
    }

    pub fn trace_state_snapshot(&self) -> String {
        use std::fmt::Write as _;
        let style = &self.style;
        let color2 = style.color2.map_or(-1, |c| i64::from(c as i32));
        let mut out = String::from("{\"layers\":[");
        self.trace_layers_into(&mut out);
        let _ = write!(
            out,
            "],\"text\":{{\"size_x\":{},\"size_y\":{},\"color\":{},\"color2\":{},\"bold\":{},\"antialias\":{},\"draw_mode\":{},\"gradation\":{},\"rotation\":{}}},",
            style.size_x,
            style.size_y,
            style.color,
            color2,
            u8::from(style.bold),
            u8::from(style.antialias),
            style.draw_mode,
            style.gradation,
            style.rotation,
        );
        out.push_str("\"buffers\":{");
        let mut ids: Vec<&LayerId> = self.nodes.keys().collect();
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        let mut first = true;
        for id in ids {
            let layer = &self.nodes[id].layer;
            let summary = if layer.is_group() {
                None
            } else {
                self.layer_surface(id).map(|surface| {
                    let texture = surface.to_texture();
                    (texture.width, texture.height, buffer_sha256_hex(&texture.rgba))
                })
            };
            if let Some((width, height, hash)) = summary {
                if !first {
                    out.push(',');
                }
                first = false;
                yu_model::json::push_json_bytes(&mut out, id.as_bytes());
                let _ = write!(out, ":{{\"w\":{width},\"h\":{height},\"hash\":\"{hash}\"}}");
            }
        }
        out.push_str("}}");
        out
    }

    pub fn trace_command_rows(
        &mut self,
        name: &str,
        args: &[ArgValue],
        direct: Option<(&[u8], Option<i64>)>,
    ) -> String {
        let (table, count) = match name {
            "CG" => (&self.cg_names, 1usize),
            "CGACT" => (&self.cgact_names, 4),
            "CGEND" => (&self.cgend_names, 1),
            _ => return String::from("null"),
        };
        let mut ids: [Option<&[u8]>; 4] = [None; 4];
        let mut idnos: [Option<i64>; 4] = [None; 4];
        let mut any = false;
        for a in args {
            let key = self.keyword_name(table, a.slot);
            if table.is_empty() && usize::from(a.slot) < count {
                if let Value::Str(b) = &a.value {
                    ids[usize::from(a.slot)] = Some(b.as_slice());
                    any = true;
                }
                continue;
            }
            let Some(key) = key else {
                continue;
            };
            let index = match key.as_ref() {
                "ID" => 0,
                "ID2" => 1,
                "ID3" => 2,
                "ID4" => 3,
                "IDNO" | "IDNO2" | "IDNO3" | "IDNO4" => {
                    let i = match key.as_ref() {
                        "IDNO" => 0,
                        "IDNO2" => 1,
                        "IDNO3" => 2,
                        _ => 3,
                    };
                    if let Value::Int(n) = &a.value {
                        idnos[i] = Some(*n);
                    }
                    continue;
                }
                _ => continue,
            };
            if index < count {
                if let Value::Str(b) = &a.value {
                    ids[index] = Some(b.as_slice());
                    any = true;
                }
            }
        }
        if let Some((id, idno)) = direct {
            ids[0] = Some(id);
            idnos[0] = idno;
            any = true;
        }
        if !any {
            return String::from("null");
        }
        let last = (0..count).rev().find(|&i| ids[i].is_some()).unwrap_or(0);
        let mut out = String::from("[");
        for i in 0..=last {
            if i > 0 {
                out.push(',');
            }
            match ids[i] {
                Some(id) => {
                    let path = self.path_interner.normalize(id, idnos[i], id.ends_with(b"/")).path;
                    match self.nodes.get(&path) {
                        Some(_) => self.trace_row_into(&path, &mut out),
                        None => out.push_str("null"),
                    }
                }
                None => out.push_str("null"),
            }
        }
        out.push(']');
        out
    }

    pub(crate) fn nodes_contains(&self, id: &LayerId) -> bool {
        self.nodes.contains_key(id)
    }

    pub(crate) fn trace_row_public(&self, id: &LayerId, out: &mut String) {
        self.trace_row_into(id, out);
    }

    pub(crate) fn trace_row_into(&self, id: &LayerId, out: &mut String) {
        use std::fmt::Write as _;
        let layer = &self.nodes[id].layer;
        let size = self.trace_layer_size(id, layer);
        let alpha_aware = self.layer_pixel_alpha(layer);
        let mut texture: Vec<u8> = Vec::new();
        match &layer.texture {
            TextureRef::Asset(name) => {
                texture.extend_from_slice(b"asset:");
                texture.extend_from_slice(name);
            }
            TextureRef::SolidBlack1x1 => texture.extend_from_slice(b"black"),
            TextureRef::Offscreen(owner) => {
                texture.extend_from_slice(format!("offscreen:{}", owner.display()).as_bytes());
            }
            TextureRef::Snapshot(_) => texture.extend_from_slice(b"snapshot"),
            TextureRef::Movie { asset, frame } => {
                texture.extend_from_slice(b"movie:");
                texture.extend_from_slice(asset);
                texture.extend_from_slice(format!("@{frame}").as_bytes());
            }
            TextureRef::None => texture.extend_from_slice(b"none"),
        }
        out.push('[');
        yu_model::json::push_json_bytes(out, id.as_bytes());
        out.push_str(",\"");
        out.push_str(match layer.kind {
            LayerKind::Image { .. } => "image",
            LayerKind::Group { .. } => "group",
        });
        out.push_str("\",");
        let _ = write!(
            out,
            "{},{},{},{},{},{},{},{},{},{},",
            layer.z,
            layer.alpha,
            layer.pending_alpha,
            u8::from(layer.visible),
            u8::from(layer.pending_visible),
            layer.blend as u8,
            layer.transform.x,
            layer.transform.y,
            size.width,
            size.height,
        );
        yu_model::json::push_json_bytes(out, &texture);
        write!(out, ",{},", u8::from(alpha_aware)).ok();
        match layer.mask.as_ref() {
            None => out.push_str("null"),
            Some(m) => yu_model::json::push_json_bytes(out, m.as_bytes()),
        }
        out.push(']');
    }
}
