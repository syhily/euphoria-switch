mod blend_table;
mod layer;
mod op;
mod primitives;
mod text;

pub use blend_table::blend_table_json;
use layer::image_format;
pub use layer::layer;
use layer::size;
use layer::texture;
pub use op::op;
pub use op::pass;
use primitives::engine_value;
use primitives::esc_bytes;
use primitives::esc_str;
pub use primitives::fmt_f64;
use primitives::opt_f64;
use primitives::opt_i64;
use text::text;
use text::text_frame_extras;

use crate::frame::Clear;
use crate::frame::CompositorFrame;
use crate::frame::TextureFilter;
use crate::frame::Viewport;
use crate::layer::BlendMode;
use crate::layer::EngineValue;
use crate::layer::ImageFormat;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::LayerStatus;
use crate::layer::RectI;
use crate::layer::SizeU32;
use crate::layer::StageArg;
use crate::layer::StageOp;
use crate::layer::TextureFactorRule;
use crate::layer::TextureRef;
use crate::layer::Transform;
use crate::layer::Transition;
use crate::op::CopyRegion;
use crate::op::CopySource;
use crate::op::CopyTiming;
use crate::op::ImageAction;
use crate::op::Op;
use crate::op::OpStatus;
use crate::pass::Pass;
use crate::pass::PassTarget;

pub(super) fn viewport(out: &mut String, v: Viewport) {
    out.push_str("{\"width\":");
    out.push_str(&v.width.to_string());
    out.push_str(",\"height\":");
    out.push_str(&v.height.to_string());
    out.push('}');
}

pub(super) fn clear(out: &mut String, c: &Clear) {
    out.push_str("{\"rgba\":[");
    for (i, ch) in c.rgba.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&ch.to_string());
    }
    out.push_str("],\"source\":");
    esc_str(
        out,
        match c.source {
            crate::frame::ClearSource::EngineDefaultBlack => "engine_default_black",
            crate::frame::ClearSource::Explicit => "explicit",
        },
    );
    out.push('}');
}

pub(super) fn filter(out: &mut String, f: &TextureFilter) {
    out.push_str("{\"mag\":");
    esc_str(out, f.mag.as_str());
    out.push_str(",\"min\":");
    esc_str(out, f.min.as_str());
    out.push_str(",\"mip\":");
    esc_str(out, f.mip.as_str());
    out.push_str(",\"source\":");
    esc_str(out, f.source.as_str());
    out.push('}');
}

fn wid(out: &mut String, v: &LayerId) {
    esc_bytes(out, v.as_bytes());
}

fn image_action(out: &mut String, a: &ImageAction) {
    esc_str(out, a.name());
}

fn diagnostics(out: &mut String, ds: &[crate::error::FrameDiag]) {
    out.push('[');
    for (i, d) in ds.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"code\":");
        esc_str(out, &d.code);
        out.push_str(",\"severity\":");
        esc_str(out, d.severity);
        out.push_str(",\"command\":");
        esc_str(out, &d.command);
        out.push_str(",\"detail\":");
        esc_str(out, &d.detail);
        out.push_str(",\"count\":");
        out.push_str(&d.count.to_string());

        if !d.at.is_empty() {
            out.push_str(",\"at\":[");
            for (j, at) in d.at.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                out.push_str("{\"script\":");
                esc_str(out, &at.script);
                out.push_str(",\"pc\":");
                out.push_str(&at.pc.to_string());
                out.push_str(",\"cmd\":");
                match &at.cmd {
                    Some(cmd) => esc_str(out, cmd),
                    None => out.push_str("null"),
                }
                out.push('}');
            }
            out.push(']');
            if d.at_more > 0 {
                out.push_str(",\"at_more\":");
                out.push_str(&d.at_more.to_string());
            }
        }
        out.push('}');
    }
    out.push(']');
}

fn window_state(out: &mut String, w: &crate::frame::WindowState) {
    out.push_str("{\"number\":");
    out.push_str(&w.number.to_string());
    out.push_str(",\"layer_set\":");
    match &w.layer_set {
        Some(id) => wid(out, id),
        None => out.push_str("null"),
    }
    out.push_str(",\"visible\":");
    out.push_str(if w.visible { "true" } else { "false" });
    out.push_str(",\"alpha\":");
    out.push_str(&w.alpha.to_string());
    out.push_str(",\"x\":");
    out.push_str(&w.x.to_string());
    out.push_str(",\"y\":");
    out.push_str(&w.y.to_string());
    out.push_str(",\"size\":");
    match w.size {
        Some(s) => size(out, s),
        None => out.push_str("null"),
    }
    out.push_str(",\"z\":");
    out.push_str(&w.z.to_string());
    out.push('}');
}

fn header(out: &mut String, f: &CompositorFrame) {
    out.push_str("{\"frame\":");
    out.push_str(&f.frame.to_string());
    out.push_str(",\"viewport\":");
    viewport(out, f.viewport);
    out.push_str(",\"dx_mode\":");
    out.push_str(&f.dx_mode.to_string());
    out.push_str(",\"clear\":");
    clear(out, &f.clear);
    out.push_str(",\"color_space\":");
    esc_str(out, f.color_space.as_str());
    out.push_str(",\"filter\":");
    filter(out, &f.filter);
    out.push_str(",\"image_probe_order\":[");
    for (i, fmt) in f.image_probe_order.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        image_format(out, *fmt);
    }
    out.push_str("],\"windows\":[");
    for (i, w) in f.windows.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        window_state(out, w);
    }
    out.push(']');
}

pub fn to_json(f: &CompositorFrame) -> String {
    let mut out = String::new();
    header(&mut out, f);
    out.push_str(",\"layers\":[");
    for (i, l) in f.layers.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        layer(&mut out, l);
    }
    out.push_str("],\"passes\":[");
    for (i, p) in f.passes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        pass(&mut out, p);
    }
    out.push_str("],\"text\":[");
    for (i, t) in f.text.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        text(&mut out, t);
    }
    out.push(']');

    text_frame_extras(&mut out, f);
    out.push_str(",\"diagnostics\":");
    diagnostics(&mut out, &f.diagnostics);
    out.push('}');
    out
}

pub fn to_display_json(f: &CompositorFrame) -> String {
    let mut out = String::new();
    header(&mut out, f);
    out.push_str(",\"layer_count\":");
    out.push_str(&f.layers.len().to_string());
    out.push_str(",\"passes\":[");
    for (i, p) in f.passes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        pass(&mut out, p);
    }
    out.push_str("],\"text\":[");
    for (i, t) in f.text.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        text(&mut out, t);
    }
    out.push(']');

    text_frame_extras(&mut out, f);
    out.push_str(",\"diagnostics\":");
    diagnostics(&mut out, &f.diagnostics);
    out.push('}');
    out
}

pub fn to_jsonl(frames: &[CompositorFrame]) -> String {
    let mut out = String::new();
    for f in frames {
        out.push_str(&to_json(f));
        out.push('\n');
    }
    out
}
