use yu_model::event::ArgValue;
use yu_model::value::Value;

use super::super::cg::image_action;
use super::super::cg::selected_cgact_action;
use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::op::CopyKind;
use crate::path;
use crate::state::GfxState;
use crate::state::query::active_params;
use crate::state::query::find_f64;
use crate::state::query::find_int;
use crate::state::query::find_str;
use crate::state::query::find_value;
use crate::state::query::flag;
use crate::state::query::int_arg;

impl GfxState {
    pub(crate) fn apply_cgact(&mut self, args: &[ArgValue]) {
        let mut ids: [Option<&[u8]>; 4] = [None, None, None, None];
        let mut idnos: [Option<i64>; 4] = [None, None, None, None];
        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> = smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cgact_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CGACT", a.slot);
                continue;
            };
            let idx = match &*name {
                "ID" => Some(0),
                "ID2" => Some(1),
                "ID3" => Some(2),
                "ID4" => Some(3),
                _ => None,
            };
            if let Some(i) = idx {
                match &a.value {
                    Value::Str(b) => ids[i] = Some(b.as_slice()),
                    _ => self.arg_type("CGACT", &name, "string", &a.value),
                }
                continue;
            }
            let idx = match &*name {
                "IDNO" => Some(0),
                "IDNO2" => Some(1),
                "IDNO3" => Some(2),
                "IDNO4" => Some(3),
                _ => None,
            };
            if let Some(i) = idx {
                match int_arg(&a.value) {
                    Some(n) => idnos[i] = Some(n),
                    None => self.arg_type("CGACT", &name, "integer", &a.value),
                }
                continue;
            }
            params.push((name, EngineValue::from_value(&a.value), a.offset));
        }

        let mut paths: [Option<LayerId>; 4] = Default::default();
        for (index, id) in ids.into_iter().enumerate() {
            if let Some(bytes) = id {
                if path::space_error(bytes) {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::LAYER_INVALID_ID,
                            format!(
                                "ID `{}` holds a space (classifier error 100242): command skipped",
                                String::from_utf8_lossy(bytes)
                            ),
                        ),
                    );
                    return;
                }
                paths[index] = Some(
                    self.path_interner
                        .normalize(bytes, idnos[index], bytes.ends_with(b"/"))
                        .path,
                );
            }
        }
        let Some(source) = paths[0].clone() else {
            self.push_diag(
                "CGACT",
                error::recoverable(error::code::ARG_MISSING, "CGACT missing ID"),
            );
            return;
        };
        if ids[0].is_some_and(|id| id.ends_with(b"/")) {
            self.flush_pending_ea();
        }
        let dest = paths[1].clone().unwrap_or_else(|| source.clone());

        let is_transition = flag(&params, "TRANSITION") || flag(&params, "TRANSITION2");
        if !is_transition && (paths[2].is_some() || paths[3].is_some()) {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::PARAM_NONVISUAL,
                    "ID3/ID4 are consumed by TRANSITION/TRANSITION2 only; official does not read them outside those actions",
                ),
            );
        }
        let selected = selected_cgact_action(&params);

        let set = find_value(&params, "SET");
        let set2 = find_value(&params, "SET2");
        let set_str = find_str(&params, "SETSTR");
        let bno = find_int(&params, "BNO");

        let fixed_px = |name: &str| find_f64(&params, name).map(|v| v / 100.0);

        let uses_fixed_region = ["FX", "FY", "FX2", "FY2"]
            .iter()
            .any(|n| find_f64(&params, n).is_some());
        let px = |name_int: &str, name_fixed: &str| -> Option<f64> {
            find_f64(&params, name_int).or_else(|| fixed_px(name_fixed))
        };

        let edge_px = |name: &str| -> Option<f64> {
            if selected == Some("RESIZE") {
                find_f64(&params, name)
            } else {
                None
            }
        };
        let mut x = px("X", "FX").or_else(|| edge_px("LEFT"));
        let mut y = px("Y", "FY").or_else(|| edge_px("TOP"));
        let mut x2 = px("X2", "FX2").or_else(|| edge_px("RIGHT"));
        let mut y2 = px("Y2", "FY2").or_else(|| edge_px("BOTTOM"));

        let active = active_params(&params);
        let raw_region = [
            "RESIZE",
            "MERGE",
            "MERGE2",
            "TRANSITION",
            "TRANSITION2",
            "XOR",
            "AND",
            "SIZE",
            "SIZE2",
            "SIZE3",
            "SIZE4",
            "SIZE5",
        ]
        .iter()
        .any(|name| active.contains(name));
        if !raw_region && let Some(size) = self.layer_surface_size(&source) {
            let max_x = f64::from(size.width.saturating_sub(1));
            let max_y = f64::from(size.height.saturating_sub(1));
            x = x.map(|v| v.round().clamp(0.0, max_x));
            y = y.map(|v| v.round().clamp(0.0, max_y));
            x2 = x2.map(|v| v.round().clamp(0.0, max_x));
            y2 = y2.map(|v| v.round().clamp(0.0, max_y));
        }

        let sx = find_f64(&params, "SX").or_else(|| find_f64(&params, "FSX").map(|v| v / 100.0));
        let sy = find_f64(&params, "SY").or_else(|| find_f64(&params, "FSY").map(|v| v / 100.0));

        match selected {
            Some("COPY" | "COPY2" | "TEXCOPY" | "TEXSSCOPY") => {
                let kind = match selected.unwrap() {
                    "COPY" => CopyKind::Copy,
                    "COPY2" => CopyKind::Copy2,
                    "TEXCOPY" => CopyKind::TexCopy,
                    _ => CopyKind::TexSsCopy,
                };
                self.cgact_copy(kind, &source, &dest, x, y, x2, y2);
                return;
            }
            Some("TRANSITION") => {
                let blend = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                self.cgact_transition(
                    &source,
                    paths[1].clone(),
                    paths[2].clone(),
                    None,
                    blend,
                    None,
                    x,
                    y,
                    false,
                );
                return;
            }
            Some("TRANSITION2") => {
                let blend = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                let blend2 = set2.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                self.cgact_transition(
                    &source,
                    paths[1].clone(),
                    paths[3].clone(),
                    paths[2].clone(),
                    blend,
                    Some(blend2),
                    x,
                    y,
                    true,
                );
                return;
            }
            Some("SWAP" | "SWAP2") => {
                self.cgact_swap(&source, &dest, selected == Some("SWAP"));
                return;
            }
            Some("TEXT") => {
                if let Some(n) = bno {
                    self.select_style_slot(n);
                }
                self.cgact_text(&source, set, set_str.map(|b| b.to_vec()), x, y, bno);
                return;
            }
            Some(name) => {
                let name = if name == "SIZE4" {
                    match find_value(&params, "SIZE4").as_ref().and_then(EngineValue::as_int) {
                        Some(1) => "SIZE4SS",
                        Some(4) | None => name,
                        Some(other) => {
                            self.push_diag(
                                "CGACT",
                                error::unimplemented(
                                    error::code::IMAGEOP_UNSUPPORTED,
                                    format!(
                                        "SIZE4={other} selects an undocumented kernel; only SIZE4=4 and SIZE4=1 are implemented, command skipped"
                                    ),
                                ),
                            );
                            return;
                        }
                    }
                } else {
                    name
                };
                if let Some(action) = image_action(name) {
                    self.cgact_image(crate::op::ImageOpInput {
                        name,
                        action,
                        source: source.clone(),
                        target: paths[1].clone(),
                        set,
                        set2,
                        set_str: set_str.map(|b| b.to_vec()),
                        sx,
                        sy,
                        x,
                        y,
                        x2,
                        y2,
                        region_from_fixed: uses_fixed_region,
                    });
                    return;
                }
            }
            None => {}
        }
        if selected.is_none()
            && let Some(n) = bno
        {
            self.select_style_slot(n);
            return;
        }

        if !params.is_empty() {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::IMAGEOP_UNSUPPORTED,
                    "CGACT without action arguments: coordinates only, nothing to do",
                ),
            );
        }
    }
}
