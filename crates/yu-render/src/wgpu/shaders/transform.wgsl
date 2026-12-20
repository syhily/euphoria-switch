struct Params {
    mode: u32,
    amount: i32,
    set2: i32,
    flags: u32,

    m: vec4<f32>,

    n: vec4<u32>,
};

@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}

fn dims() -> vec2<i32> {
    return vec2<i32>(textureDimensions(t_src));
}

fn load(p: vec2<i32>) -> vec4<u32> {
    let d = dims();
    if (p.x < 0 || p.y < 0 || p.x >= d.x || p.y >= d.y) {
        return vec4<u32>(0u, 0u, 0u, 0u);
    }
    return vec4<u32>(round(textureLoad(t_src, p, 0) * 255.0));
}

const PERM: array<u32, 96> = array<u32, 96>(
    3u, 2u, 1u, 0u, 2u, 3u, 1u, 0u, 3u, 1u, 2u, 0u, 1u, 3u, 2u, 0u,
    2u, 1u, 3u, 0u, 1u, 2u, 3u, 0u, 3u, 2u, 0u, 1u, 2u, 3u, 0u, 1u,
    3u, 0u, 2u, 1u, 0u, 3u, 2u, 1u, 2u, 0u, 3u, 1u, 0u, 2u, 3u, 1u,
    3u, 1u, 0u, 2u, 1u, 3u, 0u, 2u, 3u, 0u, 1u, 2u, 0u, 3u, 1u, 2u,
    1u, 0u, 3u, 2u, 0u, 1u, 3u, 2u, 2u, 1u, 0u, 3u, 1u, 2u, 0u, 3u,
    2u, 0u, 1u, 3u, 0u, 2u, 1u, 3u, 1u, 0u, 2u, 3u, 0u, 1u, 2u, 3u,
);

fn lcg_jump(steps: u32) -> u32 {
    var a: u32 = 0x343fdu;
    var c: u32 = 0x269ec3u;
    var ra: u32 = 1u;
    var rc: u32 = 0u;
    var left: u32 = steps;
    loop {
        if ((left & 1u) == 1u) {
            ra = ra * a;
            rc = rc * a + c;
        }
        let na = a * a;
        let nc = c * (a + 1u);
        a = na;
        c = nc;
        left = left >> 1u;
        if (left == 0u) { break; }
    }
    return ra + rc;
}

fn trunc20(x: i32) -> i32 {
    let corr = select(0, 0xfffff, x < 0);
    return (x + corr) >> 20;
}

fn pack(px: vec4<u32>) -> vec4<f32> {
    return vec4<f32>(f32(px.x) / 255.0, f32(px.y) / 255.0, f32(px.z) / 255.0, f32(px.w) / 255.0);
}

fn mosaic_axis_block(n: i32, s_param: i32, pos: i32) -> vec2<i32> {
    let s = max(s_param, 1);
    var ys = n >> 1;
    loop {
        if (ys < s) { break; }
        ys = ys - s;
    }
    var cur = 0;
    if (ys > 0) {
        if (pos < ys) { return vec2<i32>(0, min(ys, n)); }
        cur = ys;
    }
    loop {
        if (cur >= n) { break; }
        let nxt = min(cur + s, n);
        if (pos < nxt) { return vec2<i32>(cur, nxt); }
        cur = cur + s;
    }
    return vec2<i32>(0, n);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let d = dims();
    let p = vec2<i32>(floor(frag.xy));
    if (p.x < 0 || p.y < 0 || p.x >= d.x || p.y >= d.y) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    if (u.mode == 1u) {
        return pack(load(vec2<i32>(d.x - 1 - p.x, p.y)));
    }
    if (u.mode == 2u) {
        return pack(load(vec2<i32>(p.x, d.y - 1 - p.y)));
    }
    if (u.mode == 9u) {
        let fx = f32(p.x) - u.m.z;
        let fy = f32(p.y) - u.m.w;
        let sx = u.m.y * fx + u.m.x * fy + u.m.z;
        let sy = -(u.m.x) * fx + u.m.y * fy + u.m.w;

        return pack(load(vec2<i32>(i32(round(sx)), i32(round(sy)))));
    }

    var px = load(p);
    let rgb = vec3<u32>(px.x, px.y, px.z);
    if (u.mode == 0u) {
        return pack(vec4<u32>(255u - rgb.x, 255u - rgb.y, 255u - rgb.z, px.w));
    }
    if (u.mode == 3u) {
        let packed = u32(u.amount);
        let v = vec3<i32>(
            i32((packed >> 16u) & 0xFFu),
            i32((packed >> 8u) & 0xFFu),
            i32(packed & 0xFFu),
        );
        let x = vec3<i32>(rgb);
        let hi = max(v - vec3<i32>(128), vec3<i32>(0));
        let lo = max(vec3<i32>(128) - v, vec3<i32>(0));
        let delta = (((vec3<i32>(255) - x) * hi) >> vec3<u32>(7u)) - ((x * lo) >> vec3<u32>(7u));
        let out = vec3<u32>((x + delta) & vec3<i32>(255));
        return pack(vec4<u32>(out, px.w));
    }

    if (u.mode == 4u) {
        let sa = u.amount;
        let p0 = vec3<i32>(rgb);
        let l = (p0.x + p0.y + p0.z) / 3;
        let dp = p0 - vec3<i32>(l);
        let dl = vec3<i32>(l) - p0;
        var out = p0;
        if (sa < 0x80) {
            let k = 0x80 - sa;
            out = p0 + ((dl * vec3<i32>(k)) >> vec3<u32>(7u));
        } else {
            let k0 = sa - 0x80;
            let trial = p0 + ((dp * vec3<i32>(k0)) >> vec3<u32>(7u));
            var k = k0;
            for (var c = 0; c < 3; c = c + 1) {
                if (trial[c] > 0xff && dp[c] != 0) {
                    k = min(k, (0xff - p0[c]) * 0x80 / dp[c]);
                }
                if (trial[c] < 0 && dp[c] != 0) {
                    k = min(k, p0[c] * -0x80 / dp[c]);
                }
            }
            out = p0 + ((dp * vec3<i32>(k)) >> vec3<u32>(7u));
        }
        return pack(vec4<u32>(vec3<u32>(out), px.w));
    }

    if (u.mode == 5u) {
        let off = vec3<i32>(u.amount - 0x80);
        let out = clamp(vec3<i32>(rgb) + off, vec3<i32>(0), vec3<i32>(255));
        return pack(vec4<u32>(vec3<u32>(out), px.w));
    }
    if (u.mode == 6u) {
        let sum = rgb.x + rgb.y + rgb.z;
        let v = select(0u, 255u, sum >= 3u * u32(clamp(u.amount, 0, 256)));
        return pack(vec4<u32>(v, v, v, px.w));
    }

    if (u.mode == 7u) {
        let r = i32(rgb.x);
        let g = i32(rgb.y);
        let b = i32(rgb.z);
        let base = (117 * b + 601 * g + 306 * r) << 10;
        let out = vec3<i32>(
            trunc20(base + 0x11e1400),
            trunc20(base - 0x46361),
            trunc20(base - 0x2c33311),
        );
        return pack(vec4<u32>(vec3<u32>(clamp(out, vec3<i32>(0), vec3<i32>(255))), px.w));
    }
    if (u.mode == 8u) {
        let bx = mosaic_axis_block(d.x, u.amount, p.x);
        let by = mosaic_axis_block(d.y, u.amount, p.y);
        var sum = vec3<u32>(0u, 0u, 0u);
        var cnt = 0u;
        for (var yy = by.x; yy < by.y; yy = yy + 1) {
            for (var xx = bx.x; xx < bx.y; xx = xx + 1) {
                let q = load(vec2<i32>(xx, yy));
                sum = sum + vec3<u32>(q.x, q.y, q.z);
                cnt = cnt + 1u;
            }
        }
        let avg = sum / max(1u, cnt);
        return pack(vec4<u32>(avg, px.w));
    }

    if (u.mode == 10u || u.mode == 11u) {
        let r = max(1, u.amount);
        var acc = vec3<u32>(0u, 0u, 0u);
        var aacc = 0u;
        var cnt = 0u;
        if (u.mode == 10u) {
            let lo = max(0, p.x - r);
            let hi = min(d.x - 1, p.x + r);
            var k = lo;
            loop {
                if (k > hi) { break; }
                let q = load(vec2<i32>(k, p.y));
                acc = acc + vec3<u32>(q.x, q.y, q.z);
                aacc = aacc + q.w;
                cnt = cnt + 1u;
                k = k + 1;
            }
        } else {
            let lo = max(0, p.y - r);
            let hi = min(d.y - 1, p.y + r);
            var k = lo;
            loop {
                if (k > hi) { break; }
                let q = load(vec2<i32>(p.x, k));
                acc = acc + vec3<u32>(q.x, q.y, q.z);
                aacc = aacc + q.w;
                cnt = cnt + 1u;
                k = k + 1;
            }
        }
        let n = max(1u, cnt);
        let out_a = select(px.w, aacc / n, u.flags == 1u);
        return pack(vec4<u32>(acc / vec3<u32>(n), out_a));
    }

    if (u.mode >= 16u && u.mode <= 18u) {
        let amp = f32(u.amount);
        let phase = f32(u.set2);
        let horiz = (u.mode == 16u || u.mode == 18u);
        let vert = (u.mode == 17u || u.mode == 18u);
        let row_angle = (f32(p.y) + phase) * 0.01745329238474369;
        let col_angle = (f32(p.x) + phase) * 0.01745329238474369;
        var shift_x = 0;
        var shift_y = 0;
        if (horiz) { shift_x = i32(sin(row_angle) * amp); }
        if (vert) { shift_y = i32(cos(col_angle) * amp); }
        let rx = p.x + shift_x;
        let sx = select(rx, d.x - 2, rx > d.x - 1);
        let sy = clamp(p.y + shift_y, 0, d.y - 1);
        return pack(load(vec2<i32>(sx, sy)));
    }

    if (u.mode == 19u) {
        let cx = d.x / 2;
        let cy = d.y / 2;
        let maxr = max(1, i32(u.n.x));
        let dx = p.x - cx;
        let dy = p.y - cy;
        let r = clamp(i32(sqrt(f32(dx * dx + dy * dy))), 0, maxr - 1);
        let deg = f32(u.amount) / 10.0 * (1.0 - f32(r) / f32(maxr));
        let rad = deg * 0.017453292519444445;
        let cs = i32(cos(rad) * 256.0);
        let sn = i32(sin(rad) * 256.0);
        let rx = (((-dy) * sn + dx * cs) >> 8) + cx;
        let ry = ((dx * sn + cs * dy) >> 8) + cy;
        let sx = clamp(rx, 0, d.x - 1);
        let sy = clamp(ry, 0, d.y - 1);
        return pack(load(vec2<i32>(sx, sy)));
    }

    if (u.mode == 20u) {
        let x1 = d.x - 1;
        let y1 = d.y - 1;
        let it = i32(u.n.y);
        let reverse = (u.n.x == 1u);
        var bx = 0;
        var by = 0;
        var covered = false;
        var row = 0;
        var col = 0;
        if (!reverse) {
            if (p.x >= it) {
                bx = it + ((p.x - it) / 2) * 2;
                by = (p.y / 2) * 2;
                covered = (bx < x1) && (by < y1);
                row = by / 2;
                col = (bx - it) / 2;
            }
        } else {
            let x_start = x1 - 1 - it;
            let y_start = y1 - 1;
            if (p.x <= x_start + 1 && p.y <= y_start + 1) {
                bx = p.x - ((p.x - x_start) & 1);
                by = p.y - ((p.y - y_start) & 1);
                covered = (bx >= 0) && (by >= 0);
                row = (y_start - by) / 2;
                col = (x_start - bx) / 2;
            }
        }
        if (!covered) { return pack(px); }
        let k = u.n.z + u32(row) * u.n.w + u32(col);
        let state = lcg_jump(k + 1u);
        let idx = (((state >> 16u) & 0x7fffu) % 24u) * 4u;
        let role = u32((p.y - by) * 2 + (p.x - bx));
        let src_role = PERM[idx + role];
        let sx = bx + i32(src_role & 1u);
        let sy = by + i32(src_role >> 1u);
        let q = load(vec2<i32>(sx, sy));
        return pack(vec4<u32>(q.x, q.y, q.z, px.w));
    }
    return pack(px);
}
