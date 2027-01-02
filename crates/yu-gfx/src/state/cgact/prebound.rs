use yu_model::event::CgActCall;
use yu_model::value::Value;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::op::CopyKind;
use crate::op::ImageAction;
use crate::path;
use crate::state::GfxState;
use crate::state::cg::CGACT_PRIORITY;
use crate::state::cg::image_action;
use crate::state::cgact::copy::CopyOffsetPair;
use crate::state::cgact::transition::CgactTransitionBlend;
use crate::state::query::flag_value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CgActSlot {
    Set,
    Set2,
    SetStr,
    Bno,
    X(bool),
    Y(bool),
    X2(bool),
    Y2(bool),
    Sx(bool),
    Sy(bool),
    Idno,
    Action(usize),
    Other,
}

const fn is_raw_region_name(name: &[u8]) -> bool {
    matches!(
        name,
        b"RESIZE"
            | b"MERGE"
            | b"MERGE2"
            | b"TRANSITION"
            | b"TRANSITION2"
            | b"XOR"
            | b"AND"
            | b"SIZE"
            | b"SIZE2"
            | b"SIZE3"
            | b"SIZE4"
            | b"SIZE5"
    )
}

const RAW_REGION_MASK: u64 = {
    let mut mask = 0u64;
    let mut i = 0;
    while i < CGACT_PRIORITY.len() {
        if is_raw_region_name(CGACT_PRIORITY[i].as_bytes()) {
            mask |= 1 << i;
        }
        i += 1;
    }
    mask
};

const fn priority_index_const(target: &[u8]) -> usize {
    let mut i = 0;
    while i < CGACT_PRIORITY.len() {
        if CGACT_PRIORITY[i].len() == target.len() {
            let mut j = 0;
            let mut eq = true;
            while j < target.len() {
                if CGACT_PRIORITY[i].as_bytes()[j] != target[j] {
                    eq = false;
                    break;
                }
                j += 1;
            }
            if eq {
                return i;
            }
        }
        i += 1;
    }
    usize::MAX
}

const IDX_TRANSITION: usize = priority_index_const(b"TRANSITION");
const IDX_TRANSITION2: usize = priority_index_const(b"TRANSITION2");
const IDX_SIZE4: usize = priority_index_const(b"SIZE4");
const TRANSITION_MASK: u64 = (1 << IDX_TRANSITION) | (1 << IDX_TRANSITION2);

pub(crate) fn classify_cgact_slot(name: &str) -> CgActSlot {
    let pri = CGACT_PRIORITY.iter().position(|n| *n == name);
    if let Some(i) = pri {
        return CgActSlot::Action(i);
    }
    match name {
        "SET" => CgActSlot::Set,
        "SET2" => CgActSlot::Set2,
        "SETSTR" => CgActSlot::SetStr,
        "BNO" => CgActSlot::Bno,
        "X" => CgActSlot::X(false),
        "FX" => CgActSlot::X(true),
        "Y" => CgActSlot::Y(false),
        "FY" => CgActSlot::Y(true),
        "X2" => CgActSlot::X2(false),
        "FX2" => CgActSlot::X2(true),
        "Y2" => CgActSlot::Y2(false),
        "FY2" => CgActSlot::Y2(true),
        "SX" => CgActSlot::Sx(false),
        "FSX" => CgActSlot::Sx(true),
        "SY" => CgActSlot::Sy(false),
        "FSY" => CgActSlot::Sy(true),
        "IDNO" | "IDNO2" | "IDNO3" | "IDNO4" => CgActSlot::Idno,
        _ => CgActSlot::Other,
    }
}

fn value_as_int(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) if f.fract() == 0.0 => Some(*f as i64),
        _ => None,
    }
}

fn value_as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        Value::Str(_) => None,
    }
}

#[derive(Default)]
struct CgActFields {
    active_mask: u64,
    seen: u16,
    params_nonempty: bool,
    set: Option<EngineValue>,
    set2: Option<EngineValue>,
    set_str: Option<Vec<u8>>,
    bno: Option<i64>,
    size4: Option<i64>,
    x: Option<f64>,
    fx: Option<f64>,
    y: Option<f64>,
    fy: Option<f64>,
    x2: Option<f64>,
    fx2: Option<f64>,
    y2: Option<f64>,
    fy2: Option<f64>,
    sx: Option<f64>,
    fsx: Option<f64>,
    sy: Option<f64>,
    fsy: Option<f64>,
}

#[inline]
fn put_first_f64(seen: &mut u16, bit: u16, slot: &mut Option<f64>, val: Option<f64>) {
    if *seen & bit == 0 {
        *seen |= bit;
        *slot = val;
    }
}

#[inline]
fn put_first_i64(seen: &mut u16, bit: u16, slot: &mut Option<i64>, val: Option<i64>) {
    if *seen & bit == 0 {
        *seen |= bit;
        *slot = val;
    }
}

impl GfxState {
    pub(crate) fn apply_cgact_prebound(&mut self, call: &CgActCall<'_>) {
        self.windows_state.invalidate_frame();
        self.frame = call.frame;
        self.script.cur_call = call.script.zip(call.pc);
        self.script.cur_call_cmd.clear();
        self.script.cur_call_cmd.push_str("CGACT");
        self.collect_cgact_fields(call);
        self.script.cur_call = None;
    }

    fn collect_cgact_fields(&mut self, call: &CgActCall<'_>) {
        let mut fields = CgActFields {
            params_nonempty: call.idnos.iter().any(Option::is_some),
            ..CgActFields::default()
        };
        for a in call.params {
            let Some(Some(slot)) = self.script.cgact_slot_plan.get(usize::from(a.slot)) else {
                self.arg_slot_missing("CGACT", a.slot);
                continue;
            };
            fields.params_nonempty = true;
            let truthy = flag_value(&a.value);
            match *slot {
                CgActSlot::Set => {
                    if fields.set.is_none() {
                        fields.set = Some(EngineValue::from_value(&a.value));
                    }
                }
                CgActSlot::Set2 => {
                    if fields.set2.is_none() {
                        fields.set2 = Some(EngineValue::from_value(&a.value));
                    }
                }
                CgActSlot::SetStr => {
                    if fields.set_str.is_none() {
                        fields.set_str = match &a.value {
                            Value::Str(b) => Some(b.clone()),
                            _ => None,
                        };
                    }
                }
                CgActSlot::Bno => put_first_i64(&mut fields.seen, 0x1000, &mut fields.bno, value_as_int(&a.value)),
                CgActSlot::X(false) => put_first_f64(&mut fields.seen, 0x0001, &mut fields.x, value_as_f64(&a.value)),
                CgActSlot::X(true) => put_first_f64(&mut fields.seen, 0x0002, &mut fields.fx, value_as_f64(&a.value)),
                CgActSlot::Y(false) => put_first_f64(&mut fields.seen, 0x0004, &mut fields.y, value_as_f64(&a.value)),
                CgActSlot::Y(true) => put_first_f64(&mut fields.seen, 0x0008, &mut fields.fy, value_as_f64(&a.value)),
                CgActSlot::X2(false) => put_first_f64(&mut fields.seen, 0x0010, &mut fields.x2, value_as_f64(&a.value)),
                CgActSlot::X2(true) => put_first_f64(&mut fields.seen, 0x0020, &mut fields.fx2, value_as_f64(&a.value)),
                CgActSlot::Y2(false) => put_first_f64(&mut fields.seen, 0x0040, &mut fields.y2, value_as_f64(&a.value)),
                CgActSlot::Y2(true) => put_first_f64(&mut fields.seen, 0x0080, &mut fields.fy2, value_as_f64(&a.value)),
                CgActSlot::Sx(false) => put_first_f64(&mut fields.seen, 0x0100, &mut fields.sx, value_as_f64(&a.value)),
                CgActSlot::Sx(true) => put_first_f64(&mut fields.seen, 0x0200, &mut fields.fsx, value_as_f64(&a.value)),
                CgActSlot::Sy(false) => put_first_f64(&mut fields.seen, 0x0400, &mut fields.sy, value_as_f64(&a.value)),
                CgActSlot::Sy(true) => put_first_f64(&mut fields.seen, 0x0800, &mut fields.fsy, value_as_f64(&a.value)),
                CgActSlot::Idno | CgActSlot::Other => {}
                CgActSlot::Action(idx) => {
                    if truthy {
                        fields.active_mask |= 1u64 << idx;
                    }
                    if idx == IDX_SIZE4 {
                        put_first_i64(&mut fields.seen, 0x2000, &mut fields.size4, value_as_int(&a.value));
                    }
                }
            }
        }
        self.dispatch_cgact_prebound(call, fields);
    }

    fn dispatch_cgact_prebound(&mut self, call: &CgActCall<'_>, mut fields: CgActFields) {
        let mut paths: [Option<LayerId>; 4] = Default::default();
        for (index, id) in call.ids.iter().enumerate() {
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
                    self.tree
                        .path_interner
                        .normalize(bytes, None, bytes.ends_with(b"/"))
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
        if call.ids[0].is_some_and(|id| id.ends_with(b"/")) {
            self.flush_pending_ea();
        }
        let dest = paths[1].clone().unwrap_or_else(|| source.clone());

        let is_transition = fields.active_mask & TRANSITION_MASK != 0;
        if !is_transition && (paths[2].is_some() || paths[3].is_some()) {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::PARAM_NONVISUAL,
                    "ID3/ID4 are consumed by TRANSITION/TRANSITION2 only; official does not read them outside those actions",
                ),
            );
        }

        let selected = if fields.active_mask == 0 {
            None
        } else {
            CGACT_PRIORITY
                .get(fields.active_mask.trailing_zeros() as usize)
                .copied()
        };

        let uses_fixed_region =
            fields.fx.is_some() || fields.fy.is_some() || fields.fx2.is_some() || fields.fy2.is_some();
        let mut x = fields.x.or_else(|| fields.fx.map(|v| v / 100.0));
        let mut y = fields.y.or_else(|| fields.fy.map(|v| v / 100.0));
        let mut x2 = fields.x2.or_else(|| fields.fx2.map(|v| v / 100.0));
        let mut y2 = fields.y2.or_else(|| fields.fy2.map(|v| v / 100.0));
        if fields.active_mask & RAW_REGION_MASK == 0
            && let Some(size) = self.layer_surface_size(&source)
        {
            let max_x = f64::from(size.width.saturating_sub(1));
            let max_y = f64::from(size.height.saturating_sub(1));
            x = x.map(|v| v.round().clamp(0.0, max_x));
            y = y.map(|v| v.round().clamp(0.0, max_y));
            x2 = x2.map(|v| v.round().clamp(0.0, max_x));
            y2 = y2.map(|v| v.round().clamp(0.0, max_y));
        }

        let sx = fields.sx.or_else(|| fields.fsx.map(|v| v / 100.0));
        let sy = fields.sy.or_else(|| fields.fsy.map(|v| v / 100.0));

        match selected {
            Some(cmd @ ("COPY" | "COPY2" | "TEXCOPY")) => {
                let kind = match cmd {
                    "COPY" => CopyKind::Copy,
                    "COPY2" => CopyKind::Copy2,
                    _ => CopyKind::TexCopy,
                };
                self.cgact_copy(kind, &source, &dest, CopyOffsetPair { x, y, x2, y2 });
            }
            Some("TRANSITION") => {
                let blend = fields.set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                self.cgact_transition(
                    &source,
                    paths[1].clone(),
                    paths[2].clone(),
                    CgactTransitionBlend {
                        mask: None,
                        blend,
                        blend2: None,
                        x,
                        y,
                        is_t2: false,
                    },
                );
            }
            Some("TRANSITION2") => {
                let blend = fields.set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                let blend2 = fields.set2.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                self.cgact_transition(
                    &source,
                    paths[1].clone(),
                    paths[3].clone(),
                    CgactTransitionBlend {
                        mask: paths[2].clone(),
                        blend,
                        blend2: Some(blend2),
                        x,
                        y,
                        is_t2: true,
                    },
                );
            }
            Some("SWAP" | "SWAP2") => {
                self.cgact_swap(&source, &dest, selected == Some("SWAP"));
            }
            Some("TEXT") => {
                if let Some(n) = fields.bno {
                    self.select_style_slot(n);
                }
                self.cgact_text(&source, fields.set, fields.set_str.take(), x, y, fields.bno);
            }
            Some(name) => {
                let action = if name == "SIZE4" {
                    match fields.size4 {
                        Some(1) => ImageAction::SizeSupersample,
                        Some(4) | None => ImageAction::SizeBox,
                        Some(other) => {
                            self.push_diag(
                                "CGACT",
                                error::unimplemented(
                                    error::code::IMAGEOP_UNSUPPORTED,
                                    format!("SIZE4={other} is not implemented; supported values are 1 and 4"),
                                ),
                            );
                            return;
                        }
                    }
                } else if let Some(a) = image_action(name) {
                    a
                } else {
                    return;
                };
                self.cgact_image(crate::op::ImageOpInput {
                    name,
                    action,
                    source: source.clone(),
                    target: paths[1].clone(),
                    set: fields.set,
                    set2: fields.set2,
                    set_str: fields.set_str.take(),
                    sx,
                    sy,
                    x,
                    y,
                    x2,
                    y2,
                    region_from_fixed: uses_fixed_region,
                });
            }
            None => {
                if let Some(n) = fields.bno {
                    self.select_style_slot(n);
                    return;
                }
                if fields.params_nonempty {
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
    }
}
