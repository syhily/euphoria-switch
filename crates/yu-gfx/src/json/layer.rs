mod layer_group;
pub use layer_group::layer;

use super::*;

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
