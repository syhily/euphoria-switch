use crate::CopySource;
use crate::CopyTiming;
use crate::json::clear;
use crate::json::fmt_f64;
use crate::json::image_action;
use crate::json::layer;
use crate::json::layer::texture;
use crate::json::primitives::engine_value;
use crate::json::primitives::esc_bytes;
use crate::json::primitives::esc_str;
use crate::json::primitives::opt_f64;
use crate::json::primitives::opt_i64;
use crate::json::wid;
use crate::op::CopyRegion;
use crate::op::Op;
use crate::op::OpStatus;
use crate::pass::Pass;
use crate::pass::PassTarget;

pub(super) fn op_status(out: &mut String, s: OpStatus) {
    match s {
        OpStatus::Executable => out.push_str("{\"executable\":true}"),
        OpStatus::Unimplemented(why) => {
            out.push_str("{\"executable\":false,\"reason\":");
            esc_str(out, why);
            out.push('}');
        }
    }
}

pub(super) fn copy_region(out: &mut String, r: &CopyRegion) {
    match r {
        CopyRegion::Full => out.push_str("{\"kind\":\"full\"}"),
        CopyRegion::Partial { x, y, x2, y2 } => {
            out.push_str("{\"kind\":\"partial\",\"x\":");
            opt_i64(out, *x);
            out.push_str(",\"y\":");
            opt_i64(out, *y);
            out.push_str(",\"x2\":");
            opt_i64(out, *x2);
            out.push_str(",\"y2\":");
            opt_i64(out, *y2);
            out.push('}');
        }
    }
}

pub fn op(out: &mut String, o: &Op) {
    match o {
        Op::Layer(l) => {
            out.push_str("{\"op\":\"layer\",\"layer\":");
            layer(out, l);
            out.push('}');
        }
        Op::Group(g) => {
            out.push_str("{\"op\":\"group\",\"offscreen\":");
            wid(out, &g.offscreen);
            out.push_str(",\"layer\":");
            layer(out, &g.layer);
            out.push('}');
        }
        Op::Transition(t) => {
            out.push_str("{\"op\":\"transition\",\"from\":");
            texture(out, &t.from);
            out.push_str(",\"to\":");
            match &t.to {
                Some(x) => texture(out, x),
                None => out.push_str("null"),
            }
            out.push_str(",\"fade\":");
            out.push_str(&fmt_f64(t.fade));
            out.push_str(",\"tid\":");
            match &t.tid {
                Some(x) => wid(out, x),
                None => out.push_str("null"),
            }
            out.push_str(",\"layer\":");
            layer(out, &t.layer);
            out.push('}');
        }
        Op::Mask(m) => {
            out.push_str("{\"op\":\"mask\",\"mask\":");
            wid(out, &m.mask);
            out.push_str(",\"layer\":");
            layer(out, &m.layer);
            out.push('}');
        }
        Op::Copy(c) => {
            out.push_str("{\"op\":\"copy\",\"copy\":");
            out.push_str(&c.id.0.to_string());
            out.push_str(",\"kind\":");
            esc_str(out, c.kind.name());
            out.push_str(",\"source\":");
            match &c.source {
                CopySource::Layer(x) => {
                    out.push_str("{\"kind\":\"layer\",\"id\":");
                    wid(out, x);
                    out.push('}');
                }
                CopySource::Group(x) => {
                    out.push_str("{\"kind\":\"group\",\"id\":");
                    wid(out, x);
                    out.push('}');
                }

                CopySource::Screen(x) => {
                    out.push_str("{\"kind\":\"group\",\"id\":");
                    wid(out, x);
                    out.push('}');
                }
            }
            out.push_str(",\"dest\":");
            wid(out, &c.dest);
            out.push_str(",\"region\":");
            copy_region(out, &c.region);
            out.push_str(",\"timing\":");
            esc_str(
                out,
                match c.timing {
                    CopyTiming::CommandCurrent => "command_current",
                },
            );
            out.push_str(",\"status\":");
            op_status(out, c.status);
            out.push('}');
        }
        Op::Image(i) => {
            out.push_str("{\"op\":\"image\",\"source\":");
            wid(out, &i.source);
            out.push_str(",\"target\":");
            match &i.target {
                Some(t) => wid(out, t),
                None => out.push_str("null"),
            }
            out.push_str(",\"action\":");
            image_action(out, &i.action);
            out.push_str(",\"set\":");
            match &i.set {
                Some(v) => engine_value(out, v),
                None => out.push_str("null"),
            }
            out.push_str(",\"set2\":");
            match &i.set2 {
                Some(v) => engine_value(out, v),
                None => out.push_str("null"),
            }
            out.push_str(",\"setstr\":");
            match &i.set_str {
                Some(v) => esc_bytes(out, v),
                None => out.push_str("null"),
            }
            out.push_str(",\"sx\":");
            opt_f64(out, i.sx);
            out.push_str(",\"sy\":");
            opt_f64(out, i.sy);
            out.push_str(",\"x\":");
            opt_f64(out, i.x);
            out.push_str(",\"y\":");
            opt_f64(out, i.y);
            out.push_str(",\"x2\":");
            opt_f64(out, i.x2);
            out.push_str(",\"y2\":");
            opt_f64(out, i.y2);
            out.push_str(",\"status\":");
            op_status(out, i.status);
            out.push('}');
        }
    }
}

pub(super) fn pass_target(out: &mut String, t: &PassTarget) {
    match t {
        PassTarget::Screen => out.push_str("{\"kind\":\"screen\"}"),
        PassTarget::Offscreen(id) => {
            out.push_str("{\"kind\":\"offscreen\",\"id\":");
            wid(out, id);
            out.push('}');
        }
        PassTarget::Texture(id) => {
            out.push_str("{\"kind\":\"texture\",\"id\":");
            wid(out, id);
            out.push('}');
        }
    }
}

pub fn pass(out: &mut String, p: &Pass) {
    out.push_str("{\"target\":");
    pass_target(out, &p.target);
    out.push_str(",\"clear\":");
    match &p.clear {
        Some(c) => clear(out, c),
        None => out.push_str("null"),
    }
    out.push_str(",\"ops\":[");
    for (i, o) in p.ops.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        op(out, o);
    }
    out.push_str("]}");
}
