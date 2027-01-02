use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::op::CopyKind;
use crate::op::ImageAction;
use crate::path;
use crate::state::GfxState;
use crate::state::cg::image_action;
use crate::state::cg::selected_cgact_action;
use crate::state::cgact::copy::CopyOffsetPair;
use crate::state::cgact::transition::CgactTransitionBlend;
use crate::state::query::find_f64;
use crate::state::query::find_int;
use crate::state::query::find_str;
use crate::state::query::find_value;
use crate::state::query::flag;
use crate::state::query::param_truthy;

type CgactParams = smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]>;

pub(super) struct CgactArgs {
    selected: Option<&'static str>,
    set: Option<EngineValue>,
    set2: Option<EngineValue>,
    set_str: Option<Vec<u8>>,
    bno: Option<i64>,
    size4: Option<i64>,
    x: Option<f64>,
    y: Option<f64>,
    x2: Option<f64>,
    y2: Option<f64>,
    sx: Option<f64>,
    sy: Option<f64>,
    uses_fixed_region: bool,
}

impl GfxState {
    pub(crate) fn apply_cgact(&mut self, args: &[ArgValue]) {
        let Some((paths, source_is_group, params)) = self.parse_cgact_args(args) else {
            return;
        };
        let Some(source) = paths[0].clone() else {
            self.push_diag(
                "CGACT",
                error::recoverable(error::code::ARG_MISSING, "CGACT missing ID"),
            );
            return;
        };
        if source_is_group {
            self.flush_pending_ea();
        }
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
        let named = CgactArgs {
            selected,
            set: find_value(&params, "SET"),
            set2: find_value(&params, "SET2"),
            set_str: find_str(&params, "SETSTR").map(|b| b.to_vec()),
            bno: find_int(&params, "BNO"),
            size4: find_value(&params, "SIZE4").as_ref().and_then(EngineValue::as_int),
            ..self.cgact_coordinates(&params, &source)
        };
        if let Some(action) = named.selected {
            self.dispatch_cgact_action(action, &source, &paths, named);
            return;
        }
        if let Some(n) = named.bno {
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

    fn parse_cgact_args(&mut self, args: &[ArgValue]) -> Option<([Option<LayerId>; 4], bool, CgactParams)> {
        let mut ids: [Option<&[u8]>; 4] = [None, None, None, None];
        let mut params: CgactParams = smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.script.cgact_names.get(usize::from(a.slot)).cloned().flatten() else {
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
            params.push((name, EngineValue::from_value(&a.value), a.offset));
        }
        let mut paths: [Option<LayerId>; 4] = Default::default();
        for (index, id) in ids.into_iter().enumerate() {
            let Some(bytes) = id else {
                continue;
            };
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
                return None;
            }
            paths[index] = Some(
                self.tree
                    .path_interner
                    .normalize(bytes, None, bytes.ends_with(b"/"))
                    .path,
            );
        }
        let source_is_group = ids[0].is_some_and(|id| id.ends_with(b"/"));
        Some((paths, source_is_group, params))
    }

    fn cgact_coordinates(&self, params: &CgactParams, source: &LayerId) -> CgactArgs {
        let fixed_px = |name: &str| find_f64(params, name).map(|v| v / 100.0);
        let uses_fixed_region = ["FX", "FY", "FX2", "FY2"].iter().any(|n| find_f64(params, n).is_some());
        let px = |name_int: &str, name_fixed: &str| -> Option<f64> {
            find_f64(params, name_int).or_else(|| fixed_px(name_fixed))
        };
        let mut x = px("X", "FX");
        let mut y = px("Y", "FY");
        let mut x2 = px("X2", "FX2");
        let mut y2 = px("Y2", "FY2");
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
        .any(|name| param_truthy(params, name));
        if !raw_region && let Some(size) = self.layer_surface_size(source) {
            let max_x = f64::from(size.width.saturating_sub(1));
            let max_y = f64::from(size.height.saturating_sub(1));
            x = x.map(|v| v.round().clamp(0.0, max_x));
            y = y.map(|v| v.round().clamp(0.0, max_y));
            x2 = x2.map(|v| v.round().clamp(0.0, max_x));
            y2 = y2.map(|v| v.round().clamp(0.0, max_y));
        }
        CgactArgs {
            selected: None,
            set: None,
            set2: None,
            set_str: None,
            bno: None,
            size4: None,
            x,
            y,
            x2,
            y2,
            sx: find_f64(params, "SX").or_else(|| find_f64(params, "FSX").map(|v| v / 100.0)),
            sy: find_f64(params, "SY").or_else(|| find_f64(params, "FSY").map(|v| v / 100.0)),
            uses_fixed_region,
        }
    }

    fn dispatch_cgact_action(
        &mut self,
        action: &'static str,
        source: &LayerId,
        paths: &[Option<LayerId>; 4],
        args: CgactArgs,
    ) {
        let CgactArgs {
            selected: _,
            set,
            set2,
            set_str,
            bno,
            size4,
            x,
            y,
            x2,
            y2,
            sx,
            sy,
            uses_fixed_region,
        } = args;
        let dest = paths[1].clone().unwrap_or_else(|| source.clone());
        match action {
            "COPY" | "COPY2" | "TEXCOPY" => {
                let kind = match action {
                    "COPY" => CopyKind::Copy,
                    "COPY2" => CopyKind::Copy2,
                    _ => CopyKind::TexCopy,
                };
                self.cgact_copy(kind, source, &dest, CopyOffsetPair { x, y, x2, y2 });
            }
            "TRANSITION" => self.cgact_transition(
                source,
                paths[1].clone(),
                paths[2].clone(),
                CgactTransitionBlend {
                    mask: None,
                    blend: set.as_ref().and_then(EngineValue::as_int).unwrap_or(0),
                    blend2: None,
                    x,
                    y,
                    is_t2: false,
                },
            ),
            "TRANSITION2" => self.cgact_transition(
                source,
                paths[1].clone(),
                paths[3].clone(),
                CgactTransitionBlend {
                    mask: paths[2].clone(),
                    blend: set.as_ref().and_then(EngineValue::as_int).unwrap_or(0),
                    blend2: Some(set2.as_ref().and_then(EngineValue::as_int).unwrap_or(0)),
                    x,
                    y,
                    is_t2: true,
                },
            ),
            "SWAP" | "SWAP2" => self.cgact_swap(source, &dest, action == "SWAP"),
            "TEXT" => {
                if let Some(n) = bno {
                    self.select_style_slot(n);
                }
                self.cgact_text(source, set, set_str, x, y, bno);
            }
            other => {
                let action = match other {
                    "SIZE4" => match size4 {
                        Some(1) => ImageAction::SizeSupersample,
                        Some(4) | None => ImageAction::SizeBox,
                        Some(value) => {
                            self.push_diag(
                                "CGACT",
                                error::unimplemented(
                                    error::code::IMAGEOP_UNSUPPORTED,
                                    format!("SIZE4={value} is not implemented; supported values are 1 and 4"),
                                ),
                            );
                            return;
                        }
                    },
                    name => match image_action(name) {
                        Some(action) => action,
                        None => return,
                    },
                };
                self.cgact_image(crate::op::ImageOpInput {
                    name: other,
                    action,
                    source: source.clone(),
                    target: paths[1].clone(),
                    set,
                    set2,
                    set_str,
                    sx,
                    sy,
                    x,
                    y,
                    x2,
                    y2,
                    region_from_fixed: uses_fixed_region,
                });
            }
        }
    }
}
