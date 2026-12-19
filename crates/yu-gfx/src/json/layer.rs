use crate::LayerKind;
use crate::json::fmt_f64;
use crate::json::primitives::engine_value;
use crate::json::primitives::esc_bytes;
use crate::json::primitives::esc_str;
use crate::json::wid;
use crate::layer::BlendMode;
use crate::layer::ImageFormat;
use crate::layer::Layer;
use crate::layer::LayerStatus;
use crate::layer::RectI;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::layer::Transform;
use crate::layer::Transition;

pub(super) fn image_format(out: &mut String, f: ImageFormat) {
    out.push_str("{\"name\":");
    esc_str(out, f.as_str());
    out.push_str(",\"code\":");
    out.push_str(
        &match f {
            ImageFormat::Png => 1,
            ImageFormat::Bmp => 2,
            ImageFormat::Jpg => 3,
            ImageFormat::Gif => 4,
            ImageFormat::Psb => 5,

            ImageFormat::Webp => 6,

            ImageFormat::Ydg => 7,

            ImageFormat::Jxl => 8,
            ImageFormat::Qoi => 9,
            ImageFormat::Avif => 10,
            ImageFormat::Other(c) => c,
        }
        .to_string(),
    );
    out.push('}');
}

pub(super) fn texture(out: &mut String, t: &TextureRef) {
    match t {
        TextureRef::Asset(path) => {
            out.push_str("{\"kind\":\"asset\",\"path\":");
            esc_bytes(out, path);
            out.push('}');
        }
        TextureRef::SolidBlack1x1 => out.push_str("{\"kind\":\"solid_black_1x1\"}"),
        TextureRef::Offscreen(id) => {
            out.push_str("{\"kind\":\"offscreen\",\"id\":");
            wid(out, id);
            out.push('}');
        }
        TextureRef::Snapshot(id) => {
            out.push_str("{\"kind\":\"snapshot\",\"id\":");
            out.push_str(&id.0.to_string());
            out.push('}');
        }
        TextureRef::Movie { asset, frame } => {
            out.push_str("{\"kind\":\"movie\",\"asset\":");
            esc_bytes(out, asset);
            out.push_str(",\"frame\":");
            out.push_str(&frame.to_string());
            out.push('}');
        }
        TextureRef::None => out.push_str("{\"kind\":\"none\"}"),
    }
}

pub(super) fn size(out: &mut String, s: SizeU32) {
    out.push_str("{\"width\":");
    out.push_str(&s.width.to_string());
    out.push_str(",\"height\":");
    out.push_str(&s.height.to_string());
    out.push('}');
}

pub(super) fn rect(out: &mut String, r: &RectI) {
    out.push_str("{\"x\":");
    out.push_str(&r.x.to_string());
    out.push_str(",\"y\":");
    out.push_str(&r.y.to_string());
    out.push_str(",\"width\":");
    out.push_str(&r.width.to_string());
    out.push_str(",\"height\":");
    out.push_str(&r.height.to_string());
    out.push('}');
}

pub(super) fn transform(out: &mut String, t: &Transform) {
    out.push_str("{\"x\":");
    out.push_str(&t.x.to_string());
    out.push_str(",\"y\":");
    out.push_str(&t.y.to_string());

    let a = &t.affine;
    out.push_str(",\"affine\":{");
    for (i, (name, value)) in [
        ("FBX", a.bx),
        ("FBY", a.by),
        ("FCX", a.cx),
        ("FCY", a.cy),
        ("FRX", a.rx),
        ("FRY", a.ry),
        ("FRZ", a.rz),
        ("FEX", a.ex),
        ("FEY", a.ey),
        ("FEZ", a.ez),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            out.push(',');
        }
        esc_str(out, name);
        out.push(':');
        out.push_str(&value.to_string());
    }
    out.push_str(",\"FSD\":");
    out.push_str(&a.sd.to_string());
    out.push_str(",\"FMD\":");
    out.push_str(&a.md.to_string());
    out.push_str(",\"FQU\":");
    out.push_str(&a.qu.to_string());
    out.push_str(",\"F\":");
    out.push_str(&a.flags.to_string());
    out.push_str("}}");
}

pub(super) fn transition(out: &mut String, t: &Transition) {
    out.push_str("{\"t\":");
    out.push_str(&t.t.to_string());
    out.push_str(",\"ta\":");
    out.push_str(&t.ta.to_string());
    out.push_str(",\"tid\":");
    match &t.tid {
        Some(id) => wid(out, id),
        None => out.push_str("null"),
    }
    out.push_str(",\"tid_raw\":");
    match &t.tid_raw {
        Some(b) => esc_bytes(out, b),
        None => out.push_str("null"),
    }
    out.push_str(",\"fade\":");
    match t.fade_value() {
        Some(v) => out.push_str(&fmt_f64(v)),
        None => out.push_str("null"),
    }
    out.push('}');
}

pub(super) fn blend(out: &mut String, b: BlendMode) {
    out.push_str("{\"code\":");
    out.push_str(&b.code().to_string());
    out.push_str(",\"name\":");
    esc_str(out, b.name());
    out.push_str(",\"confidence\":");
    esc_str(out, b.confidence().as_str());
    out.push_str(",\"path\":");
    esc_str(out, if b.needs_shader() { "shader" } else { "fixed" });
    out.push('}');
}

pub(crate) fn layer_status(out: &mut String, s: LayerStatus) {
    match s {
        LayerStatus::Executable => out.push_str("{\"executable\":true}"),
        LayerStatus::Unimplemented(why) => {
            out.push_str("{\"executable\":false,\"reason\":");
            esc_str(out, why);
            out.push('}');
        }
    }
}

pub fn layer(out: &mut String, l: &Layer) {
    out.push_str("{\"id\":");
    wid(out, &l.id);
    out.push_str(",\"seq\":");
    out.push_str(&l.seq.to_string());
    out.push_str(",\"z\":");
    out.push_str(&l.z.to_string());
    out.push_str(",\"alpha\":");
    out.push_str(&l.alpha.to_string());
    out.push_str(",\"pending_alpha\":");
    out.push_str(&l.pending_alpha.to_string());
    out.push_str(",\"pending_alpha_dirty\":");
    out.push_str(if l.pending_alpha_dirty { "true" } else { "false" });
    out.push_str(",\"blend\":");
    blend(out, l.blend);
    out.push_str(",\"visible\":");
    out.push_str(if l.visible { "true" } else { "false" });
    out.push_str(",\"pending_visible\":");
    out.push_str(if l.pending_visible { "true" } else { "false" });
    out.push_str(",\"pending_visible_dirty\":");
    out.push_str(if l.pending_visible_dirty { "true" } else { "false" });
    out.push_str(",\"kind\":");
    match &l.kind {
        LayerKind::Image { size: image_size } => {
            out.push_str("{\"kind\":\"image\",\"size\":");
            match image_size {
                Some(s) => size(out, *s),
                None => out.push_str("null"),
            }
            out.push('}');
        }
        LayerKind::Group { size: group_size } => {
            out.push_str("{\"kind\":\"group\",\"size\":");
            match group_size {
                Some(s) => size(out, *s),
                None => out.push_str("null"),
            }
            out.push('}');
        }
    }
    out.push_str(",\"texture\":");
    texture(out, &l.texture);
    out.push_str(",\"parts\":[");
    for (i, p) in l.parts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"texture\":");
        texture(out, &p.texture);
        out.push_str(",\"raw\":[");
        for (j, v) in p.raw.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(&v.to_string());
        }
        out.push_str("]}");
    }
    out.push_str("],\"transform\":");
    transform(out, &l.transform);
    out.push_str(",\"mask\":");
    match &l.mask {
        Some(m) => wid(out, m),
        None => out.push_str("null"),
    }
    out.push_str(",\"transition\":");
    match &l.transition {
        Some(t) => transition(out, t),
        None => out.push_str("null"),
    }
    out.push_str(",\"clip\":");
    match &l.clip {
        Some(r) => rect(out, r),
        None => out.push_str("null"),
    }
    out.push_str(",\"status\":");
    layer_status(out, l.status);
    out.push_str(",\"extra\":[");
    for (i, (k, v)) in l.extra.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        esc_str(out, k);
        out.push_str(",\"value\":");
        engine_value(out, v);
        out.push('}');
    }
    out.push_str("]}");
}
