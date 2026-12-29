const TILE_WIDTH = 32u;
const IDENTITY = 0xffffffffu;

fn tile_count() -> u32 {
    return (u.clip_w + TILE_WIDTH - 1u) / TILE_WIDTH;
}

fn prefix_slot(tile: vec2u) -> u32 {
    return tile.y * (tile_count() + 1u) + tile.x;
}

fn row_slot(y: u32) -> u32 {
    return prefix_slot(vec2u(tile_count(), y));
}

fn evaluate(op: vec4u, value: vec4u) -> vec4u {
    let increment = select(vec4u(0), vec4u(1), value >= (op >> vec4u(8)));
    return select((op & vec4u(255)) + increment, value, op == vec4u(IDENTITY));
}

fn compose(first: vec4u, second: vec4u) -> vec4u {
    let a = first & vec4u(255);
    let b = second & vec4u(255);
    let cut = second >> vec4u(8);
    let value = b + select(vec4u(0), vec4u(1), a >= cut);
    let threshold = select(vec4u(256), first >> vec4u(8), a + 1u == cut);
    let combined = value | (threshold << vec4u(8));
    return select(select(combined, second, first == vec4u(IDENTITY)), first, second == vec4u(IDENTITY));
}

fn transfer(offset: vec4u, input: vec4u, weight: vec4u) -> vec4u {
    let product = input * weight;
    let base = min(vec4u(255), offset + (product >> vec4u(8)));
    let gap = (256u - (product & vec4u(255))) << vec4u(8);
    let estimate = min(vec4u(256), vec4u(vec4f(gap) / vec4f(weight) + 0.5));
    let cut = min(vec4u(256), estimate + select(vec4u(0), vec4u(1), estimate * weight < gap));
    return base | (select(cut, vec4u(256), base == vec4u(255)) << vec4u(8));
}

fn carry_range(tile: vec2u) -> vec2u {
    var start = 0u;
    if ((u.flags & 1u) != 0u) { start = aligned_start(tile.y); }
    let end = start + ((u.clip_w - start) & ~1u);
    let x = tile.x * TILE_WIDTH;
    return vec2u(max(x, start), min(x + TILE_WIDTH, end));
}

fn lane_weight(s: vec4u) -> vec4u {
    if (u.mode_code == 5u) { return s + 1u; }
    return vec4u(256u - s.a);
}

fn mask_transfer(d: vec4u, s: vec4u, m: vec4u) -> vec4u {
    let weight = mask_lane_weight(m);
    return transfer(d - ((d * weight) >> vec4u(8)), s, weight);
}

fn resolve_tile(tile: vec2u) {
    let slot = prefix_slot(tile);
    let range = carry_range(tile);
    let masked_draw = (u.flags & 2u) != 0u;
    let screen = u.mode_code == 5u;
    var state = evaluate(prefixes[slot], prefixes[row_slot(tile.y)]);
    for (var x = tile.x * TILE_WIDTH; x < min(u.clip_w, (tile.x + 1u) * TILE_WIDTH); x++) {
        let body = x >= range.x && x < range.y;
        let xy = vec2u(x, tile.y);
        let p = position(xy);
        let d = rgba(textureLoad(dst_tex, p, 0));
        let s = source(p);
        var result: vec4u;
        if (masked_draw) {
            let m = mask(p);
            if (!body) {
                let w = mask_weight(m);
                let diff = ((vec4i(d) - vec4i(s)) * w) >> vec4u(8);
                result = select(d, vec4u(vec4i(d) - diff), w > vec4i(1));
            } else {
                let op = mask_transfer(d, s, m);
                if ((x & 1u) == 0u) {
                    state = evaluate(op, state);
                    result = state;
                } else {
                    result = op & vec4u(255);
                }
            }
        } else if (!body) {
            if (screen) { result = blend_target(d, s); } else { result = normal(d, s, xy); }
        } else {
            let weight = lane_weight(s);
            let op = transfer(vec4u(0), d, weight);
            let odd = screen && (x & 1u) != 0u;
            let prev = select(state.xy, state.zw, odd);
            let term = evaluate(op, vec4u(prev.y, 0u, prev.x, 0u));
            state = select(vec4u(term.bg, state.zw), vec4u(state.xy, term.bg), odd);
            if (screen) {
                result = min(vec4u(255), d + max(s, term) - term);
            } else {
                result = min(vec4u(255), term + ((s * (s.a + 1u)) >> vec4u(8)));
            }
        }
        store_pixel(p, result);
    }
}

@compute @workgroup_size(8, 8)
fn exact_tiles(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= tile_count() || id.y >= u.clip_h) { return; }
    let range = carry_range(id.xy);
    let masked_draw = (u.flags & 2u) != 0u;
    let stride = select(1u, 2u, masked_draw);
    var summary = vec4u(IDENTITY);
    for (var x = range.x; x < range.y; x += stride) {
        let p = position(vec2u(x, id.y));
        let d = rgba(textureLoad(dst_tex, p, 0));
        let s = source(p);
        if (masked_draw) {
            summary = compose(summary, mask_transfer(d, s, mask(p)));
        } else {
            let op = transfer(vec4u(0), d, lane_weight(s));
            let pair = vec2u(op.b, (op.g & 255u) | 65536u);
            let odd = u.mode_code == 5u && (x & 1u) != 0u;
            let skip = vec2u(IDENTITY);
            summary = compose(summary, select(vec4u(pair, skip), vec4u(skip, pair), odd));
        }
    }
    prefixes[prefix_slot(id.xy)] = summary;
}

@compute @workgroup_size(64)
fn exact_rows(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= u.clip_h) { return; }
    var acc = vec4u(IDENTITY);
    let base = prefix_slot(vec2u(0u, id.x));
    for (var i = 0u; i < tile_count(); i++) {
        let item = prefixes[base + i];
        prefixes[base + i] = acc;
        acc = compose(acc, item);
    }
    prefixes[row_slot(id.x)] = select(acc, vec4u(0), u.mode_code == 5u);
}

@compute @workgroup_size(1)
fn exact_seeds() {
    var seed = vec4u(0);
    for (var y = 0u; y < u.clip_h; y++) {
        let slot = row_slot(y);
        let item = prefixes[slot];
        prefixes[slot] = seed;
        seed = evaluate(item, seed);
    }
}

@compute @workgroup_size(8, 8)
fn exact_resolve(@builtin(global_invocation_id) id: vec3u) {
    if (id.x < tile_count() && id.y < u.clip_h) { resolve_tile(id.xy); }
}
