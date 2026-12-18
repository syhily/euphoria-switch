use super::*;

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
    out.push_str(if l.pending_alpha_dirty {
        "true"
    } else {
        "false"
    });
    out.push_str(",\"blend\":");
    blend(out, l.blend);
    out.push_str(",\"visible\":");
    out.push_str(if l.visible { "true" } else { "false" });
    out.push_str(",\"pending_visible\":");
    out.push_str(if l.pending_visible { "true" } else { "false" });
    out.push_str(",\"pending_visible_dirty\":");
    out.push_str(if l.pending_visible_dirty {
        "true"
    } else {
        "false"
    });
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
