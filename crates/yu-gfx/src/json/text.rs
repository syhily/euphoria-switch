use crate::json::primitives::esc_bytes;
use crate::json::wid;

pub(super) fn text(out: &mut String, t: &crate::text::TextRun) {
    out.push_str("{\"id\":");
    wid(out, &t.id);
    out.push_str(",\"bytes\":");
    esc_bytes(out, &t.bytes);
    out.push_str(",\"style\":{\"name\":");
    match &t.style.name {
        Some(n) => esc_bytes(out, n),
        None => out.push_str("null"),
    }
    out.push_str(",\"font_no\":");
    match t.style.font_no {
        Some(v) => out.push_str(&v.to_string()),
        None => out.push_str("null"),
    }
    out.push_str(",\"color\":");
    out.push_str(&t.style.color.to_string());
    out.push_str(",\"color2\":");
    match t.style.color2 {
        Some(c) => out.push_str(&c.to_string()),
        None => out.push_str("null"),
    }
    out.push_str(",\"size_x\":");
    out.push_str(&t.style.size_x.to_string());
    out.push_str(",\"size_y\":");
    out.push_str(&t.style.size_y.to_string());
    out.push_str(",\"bold\":");
    out.push_str(if t.style.bold { "true" } else { "false" });
    out.push_str(",\"antialias\":");
    out.push_str(if t.style.antialias { "true" } else { "false" });
    out.push_str(",\"draw_mode\":");
    out.push_str(&t.style.draw_mode.to_string());
    out.push_str(",\"gradation\":");
    out.push_str(&t.style.gradation.to_string());
    out.push_str(",\"rotation\":");
    out.push_str(&t.style.rotation.to_string());
    out.push_str(",\"line_spacing\":");
    match t.style.line_spacing {
        Some(v) => out.push_str(&v.to_string()),
        None => out.push_str("null"),
    }
    out.push_str(",\"stroke\":");
    match &t.style.stroke {
        Some(s) => {
            out.push_str("{\"color\":");
            out.push_str(&s.color.to_string());
            out.push_str(",\"width\":");
            out.push_str(&s.width.to_string());
            out.push('}');
        }
        None => out.push_str("null"),
    }
    out.push_str("},\"origin\":");
    match t.origin {
        Some((x, y)) => {
            out.push('[');
            out.push_str(&x.to_string());
            out.push(',');
            out.push_str(&y.to_string());
            out.push(']');
        }
        None => out.push_str("null"),
    }
    out.push_str(",\"atlas\":");
    match &t.atlas {
        Some(a) => {
            out.push_str("{\"key\":");
            esc_bytes(out, &a.key);
            out.push_str(",\"version\":");
            out.push_str(&a.version.to_string());
            out.push('}');
        }
        None => out.push_str("null"),
    }
    out.push_str(",\"frame\":");
    out.push_str(&t.frame.to_string());
    out.push_str(",\"flags\":");
    match &t.flags {
        Some(f) => esc_bytes(out, f),
        None => out.push_str("null"),
    }
    out.push('}');
}

pub(super) fn text_frame_extras(out: &mut String, f: &crate::frame::CompositorFrame) {
    if let Some(l) = &f.text_layout {
        out.push_str(",\"text_layout\":{\"target\":");
        match &l.target {
            Some(t) => wid(out, t),
            None => out.push_str("null"),
        }
        out.push_str(",\"origin\":[");
        out.push_str(&l.origin.0.to_string());
        out.push(',');
        out.push_str(&l.origin.1.to_string());
        out.push_str("],\"style\":{\"color\":");
        out.push_str(&l.style.color.to_string());
        out.push_str(",\"size_x\":");
        out.push_str(&l.style.size_x.to_string());
        out.push_str(",\"size_y\":");
        out.push_str(&l.style.size_y.to_string());
        out.push_str(",\"bold\":");
        out.push_str(if l.style.bold { "true" } else { "false" });
        out.push_str("},\"line_height\":");
        out.push_str(&l.line_height.to_string());
        out.push_str(",\"chars\":");
        out.push_str(&l.chars.to_string());
        out.push_str(",\"flags_source\":\"text_flag\",\"glyphs\":[");
        for (i, g) in l.glyphs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"bytes\":");
            esc_bytes(out, &g.bytes);
            out.push_str(",\"full\":");
            out.push_str(if g.full { "true" } else { "false" });
            out.push_str(",\"x\":");
            out.push_str(&g.x.to_string());
            out.push_str(",\"y\":");
            out.push_str(&g.y.to_string());
            out.push_str(",\"w\":");
            out.push_str(&g.width.to_string());
            out.push_str(",\"h\":");
            out.push_str(&g.height.to_string());
            out.push_str(",\"fg\":");
            out.push_str(&g.style.fg.to_string());
            out.push_str(",\"bg\":");
            out.push_str(&g.style.bg.to_string());
            out.push_str(",\"aa\":");
            out.push_str(if g.style.antialias { "true" } else { "false" });
            out.push_str(",\"gradation\":");
            out.push_str(&g.style.gradation.to_string());
            out.push_str(",\"bold\":");
            out.push_str(if g.style.bold { "true" } else { "false" });
            out.push('}');
        }
        out.push_str("]}");
    }
    if !f.text_draws.is_empty() {
        out.push_str(",\"text_draws\":[");
        for (i, d) in f.text_draws.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"target\":");
            wid(out, &d.target);
            out.push_str(",\"bytes\":");
            esc_bytes(out, &d.bytes);
            out.push_str(",\"x\":");
            out.push_str(&d.x.to_string());
            out.push_str(",\"y\":");
            out.push_str(&d.y.to_string());
            out.push_str(",\"set\":");
            out.push_str(&d.set.to_string());
            out.push_str(",\"bno\":");
            match d.bno {
                Some(v) => out.push_str(&v.to_string()),
                None => out.push_str("null"),
            }

            if let Some(img) = &d.image {
                out.push_str(",\"image\":{\"asset\":");
                esc_bytes(out, &img.asset);
                out.push_str(",\"width\":");
                out.push_str(&img.width.to_string());
                out.push_str(",\"height\":");
                out.push_str(&img.height.to_string());
                out.push_str(",\"tint\":");
                match img.tint {
                    Some(v) => out.push_str(&v.to_string()),
                    None => out.push_str("null"),
                }
                out.push('}');
            }
            out.push('}');
        }
        out.push(']');
    }
}
