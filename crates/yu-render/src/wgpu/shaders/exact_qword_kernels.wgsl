fn table_value(d: u32, s: u32) -> u32 {
    let p = vec2i(i32(d), i32(s));
    let i = u.mode_code - 3u;
    var values: vec4u;
    switch (i >> 2u) {
        case 0u: { values = textureLoad(tbl0, p, 0); }
        case 1u: { values = textureLoad(tbl1, p, 0); }
        case 2u: { values = textureLoad(tbl2, p, 0); }
        default: { values = textureLoad(tbl3, p, 0); }
    }
    return values[i & 3u];
}

fn blend_target(d: vec4u, s: vec4u) -> vec4u {
    switch u.mode_code {
        case 0u: { return s; }
        case 1u: { return min(d + s, vec4u(255)); }
        case 2u: { return max(d, s) - d; }
        default: {
            return vec4u(table_value(d.r, s.r), table_value(d.g, s.g), table_value(d.b, s.b), table_value(d.a, s.a));
        }
    }
}

fn mask_weight(m: vec4u) -> vec4i {
    if (u.ta == 256) {
        return select(vec4i(0), vec4i(u.layer_a), vec4i(m) >= vec4i(256 - u.t));
    }
    let base = (u.ta >> 1u) * u.t - (u.ta << 7u) + u.t;
    let v = min(((vec4i(m) * u.ta) >> vec4u(1)) + base, vec4i(255));
    return ((v + 1) * u.layer_a) >> vec4u(8);
}

fn mask_lane_weight(m: vec4u) -> vec4u {
    let half_ta = u.ta >> 1u;
    let base = u32(u.t * (1 + half_ta) - (u.ta << 7u));
    let pair = (base << 16u) + base;
    let raw = m * u32(half_ta) + vec4u(pair, pair >> 16u, pair, pair >> 16u);
    let signed = bitcast<vec4i>(raw << vec4u(16)) >> vec4u(16);
    return vec4u(clamp(signed, vec4i(0), vec4i(255))) + 1u;
}

fn aligned_start(y: u32) -> u32 {
    return ((y + u32(u.clip_y0)) * u.dst_w + u32(u.clip_x0)) & 1u;
}

fn normal(d: vec4u, s: vec4u, xy: vec2u) -> vec4u {
    let a = min(u32(u.layer_a), 256u);
    let pixel = (u.flags & 1u) != 0u;
    let start = aligned_start(xy.y);
    let body = xy.x >= start && xy.x < start + ((u.clip_w - start) & ~1u);
    if (pixel) {
        let weight = (s.a * a >> 8u) + 1u;
        if (body) {
            return min(vec4u(255), ((s * weight) >> vec4u(8)) + ((d * (257u - weight)) >> vec4u(8)));
        }
        return vec4u((d.rgb * (256u - weight) + s.rgb * weight) >> vec3u(8), d.a);
    }
    let bias = select(0u, 128u, body && a == 128u);
    return (d * (256u - a) + s * a + bias) >> vec4u(8);
}

fn unmasked(d: vec4u, s: vec4u, xy: vec2u) -> vec4u {
    let a = min(u32(u.layer_a), 256u);
    if (u.mode_code == 0u) { return normal(d, s, xy); }
    if ((u.flags & 1u) != 0u) {
        let w = ((s.a + 1u) * a) >> 8u;
        return vec4u((d.rgb * (256u - w) + blend_target(d, s).rgb * w) >> vec3u(8), d.a);
    }
    if (u.mode_code == 3u && a == 256u) { return (d * (s + 1u)) >> vec4u(8); }
    if (xy.x < (u.clip_w & ~1u)) {
        if (u.mode_code == 1u) { return min(d + ((s * a) >> vec4u(8)), vec4u(255)); }
        if (a == 256u) {
            switch u.mode_code {
                case 6u: { return max(d, s); }
                case 7u: { return min(d, s); }
                case 13u: { return max(d + s, vec4u(255)) - 255u; }
                case 17u: { return clamp(d + 2u * s, vec4u(256), vec4u(511)) - 256u; }
                default: {}
            }
        }
    }
    let t = blend_target(d, s);
    if (u.mode_code == 8u && a < 256u) {
        let delta = (vec4i(t) - vec4i(d)) * i32(a);
        return vec4u(vec4i(d) + sign(delta) * (abs(delta) >> vec4u(8)));
    }
    return (d * (256u - a) + t * a) >> vec4u(8);
}

fn masked(d: vec4u, s: vec4u, m: vec4u) -> vec4u {
    let w = mask_weight(m).b;
    if (w <= 1) { return d; }
    let delta = vec3i(blend_target(d, s).rgb) - vec3i(d.rgb);
    var color: vec3i;
    if ((u.flags & 1u) != 0u) {
        let alpha = i32(s.a) + select(1, 0, u.mode_code == 0u);
        color = vec3i(d.rgb) + ((delta * (alpha * w)) >> vec3u(16));
    } else if (u.mode_code == 0u && (u.layer_a >> 8u) == 1) {
        color = vec3i(d.rgb) - ((-delta * w) >> vec3u(8));
    } else {
        color = vec3i(d.rgb) + ((delta * w) >> vec3u(8));
    }
    return vec4u(vec3u(color), d.a);
}

fn position(xy: vec2u) -> vec2i {
    return vec2i(u.clip_x0, u.clip_y0) + vec2i(xy);
}

@compute @workgroup_size(8, 8)
fn exact_compose_main(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= u.clip_w || id.y >= u.clip_h) { return; }
    let p = position(id.xy);
    let d = rgba(textureLoad(dst_tex, p, 0));
    store_pixel(p, unmasked(d, source(p), id.xy));
}

@compute @workgroup_size(8, 8)
fn exact_mask_main(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= u.clip_w || id.y >= u.clip_h) { return; }
    let p = position(id.xy);
    let d = rgba(textureLoad(dst_tex, p, 0));
    store_pixel(p, masked(d, source(p), mask(p)));
}
