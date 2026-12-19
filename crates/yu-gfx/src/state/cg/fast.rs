use std::sync::Arc;

use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::path;
use crate::state::GfxState;
use crate::state::frame::FastCg;
use crate::state::query::int_arg;
use crate::state::query::trunc_f64_to_i64;
impl GfxState {
    pub(crate) fn try_apply_cg_fast(&mut self, id: &[u8], idno: Option<i64>, args: &[ArgValue]) -> FastCg {
        if args.iter().any(|arg| arg.compound > 2) {
            return FastCg::Miss;
        }
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        let is_dir = path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        let Some(node) = self.nodes.get_mut(path_buf.as_slice()) else {
            return FastCg::Miss;
        };
        if !node.accepts_fast_cg(is_dir) {
            return FastCg::Miss;
        }
        if let [arg] = args {
            if let Some(name) = self.cg_names.get(usize::from(arg.slot)).and_then(Option::as_ref) {
                if matches!(&**name, "LINT" | "LINT2") {
                    if let Value::Int(value) = arg.value {
                        return node.set_number(name, value);
                    }
                }
            }
        }
        let prev_alpha = node.layer.alpha;
        let prev_pending_visible = (node.layer.pending_visible, node.layer.pending_visible_dirty);
        let prev_pending_alpha = (node.layer.pending_alpha, node.layer.pending_alpha_dirty);
        let prev_x = node.layer.transform.x;
        let prev_y = node.layer.transform.y;
        let prev_z = node.layer.z;

        let mut pending_visible = prev_pending_visible;
        let mut pending_alpha = prev_pending_alpha;
        let mut x = prev_x;
        let mut y = prev_y;
        let mut z = prev_z;
        let mut has_z = false;

        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).and_then(Option::as_deref) else {
                return FastCg::Miss;
            };
            match name {
                "ID" | "IDNO" => {}
                "E" => {
                    let Some(n) = int_arg(&a.value) else {
                        return FastCg::Miss;
                    };
                    pending_visible = (n != 0, true);
                }
                "A" => {
                    let Some(n) = int_arg(&a.value) else {
                        return FastCg::Miss;
                    };
                    let base = if a.offset { i64::from(prev_alpha) } else { 0 };
                    pending_alpha = (base.saturating_add(n).clamp(0, 256) as i16, true);
                }
                "X" => {
                    let v = match &a.value {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => trunc_f64_to_i64(*f) as f64,
                        Value::Str(_) => return FastCg::Miss,
                    };
                    x = if a.offset { x + v } else { v };
                }
                "Y" => {
                    let v = match &a.value {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => trunc_f64_to_i64(*f) as f64,
                        Value::Str(_) => return FastCg::Miss,
                    };
                    y = if a.offset { y + v } else { v };
                }
                "Z" => {
                    let n = match &a.value {
                        Value::Int(i) => *i,
                        Value::Float(f) => trunc_f64_to_i64(*f),
                        _ => return FastCg::Miss,
                    };
                    z = if a.offset { z + n } else { n };
                    has_z = true;
                }
                _ => return FastCg::Miss,
            }
        }

        let layer_id = node.layer.id.clone();
        let needs_z_reinsert = has_z && (z != prev_z || self.has_later_same_z_sibling(&layer_id, z));
        if pending_visible == prev_pending_visible
            && pending_alpha == prev_pending_alpha
            && x.to_bits() == prev_x.to_bits()
            && y.to_bits() == prev_y.to_bits()
            && !needs_z_reinsert
        {
            return FastCg::NoOp;
        }
        let next_seq = needs_z_reinsert.then(|| self.next_seq());
        let node = self.nodes.get_mut(&layer_id).expect("node verified present above");
        let layer = Arc::make_mut(&mut node.layer);
        (layer.pending_visible, layer.pending_visible_dirty) = pending_visible;
        (layer.pending_alpha, layer.pending_alpha_dirty) = pending_alpha;
        layer.transform.x = x;
        layer.transform.y = y;
        layer.z = z;
        if let Some(seq) = next_seq {
            layer.seq = seq;
            self.invalidate_order(&layer_id);
        }
        FastCg::Changed
    }
}
