struct Mm {
    b: array<u32, 8>,
}

struct U64Pair {
    lo: u32,
    hi: u32,
}

var<private> row_len: u32;
var<private> row_mm1: U64Pair;
var<private> row_mm3: U64Pair;
var<private> row_lut: array<i32, 256>;

fn mm_zero() -> Mm {
    var m: Mm;
    for (var i = 0u; i < 8u; i++) { m.b[i] = 0u; }
    return m;
}

fn mm_from_u32(v: u32) -> Mm {
    var m: Mm;
    m.b[0] = v & 0xffu;
    m.b[1] = (v >> 8u) & 0xffu;
    m.b[2] = (v >> 16u) & 0xffu;
    m.b[3] = (v >> 24u) & 0xffu;
    for (var i = 4u; i < 8u; i++) { m.b[i] = 0u; }
    return m;
}

fn mm_from_pair(p: U64Pair) -> Mm {
    var m: Mm;
    for (var i = 0u; i < 4u; i++) {
        m.b[i] = (p.lo >> (i * 8u)) & 0xffu;
        m.b[i + 4u] = (p.hi >> (i * 8u)) & 0xffu;
    }
    return m;
}

fn mm_as_pair(m: Mm) -> U64Pair {
    var lo = 0u;
    var hi = 0u;
    for (var i = 0u; i < 4u; i++) {
        lo |= m.b[i] << (i * 8u);
        hi |= m.b[i + 4u] << (i * 8u);
    }
    return U64Pair(lo, hi);
}

fn mm_splat_word(w: u32) -> Mm {
    var m: Mm;
    for (var i = 0u; i < 4u; i++) {
        m.b[2u * i] = w & 0xffu;
        m.b[2u * i + 1u] = (w >> 8u) & 0xffu;
    }
    return m;
}



fn dst_slice8(p: u32) -> Mm {
    var m: Mm;
    for (var i = 0u; i < 8u; i++) { m.b[i] = d_get(p + i); }
    return m;
}
fn src_slice8(p: u32) -> Mm {
    var m: Mm;
    for (var i = 0u; i < 8u; i++) { m.b[i] = s_get(p + i); }
    return m;
}
fn dst_u32(p: u32) -> u32 {
    return d_get(p) | (d_get(p + 1u) << 8u) | (d_get(p + 2u) << 16u) | (d_get(p + 3u) << 24u);
}

fn src_u32(p: u32) -> u32 {
    return s_get(p) | (s_get(p + 1u) << 8u) | (s_get(p + 2u) << 16u) | (s_get(p + 3u) << 24u);
}

fn store_dst_mm(p: u32, m: Mm) {
    for (var i = 0u; i < 8u; i++) { d_set(p + i, m.b[i]); }
}

fn unpacklbw(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        out.b[2u * i] = a.b[i];
        out.b[2u * i + 1u] = b.b[i];
    }
    return out;
}

fn punpckldq(a: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        out.b[i] = a.b[i];
        out.b[i + 4u] = a.b[i];
    }
    return out;
}

fn pshufw(m: Mm, imm: u32) -> Mm {
    var w: array<u32, 4>;
    for (var i = 0u; i < 4u; i++) {
        w[i] = m.b[2u * i] | (m.b[2u * i + 1u] << 8u);
    }
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let sel = (imm >> (i * 2u)) & 3u;
        let v = w[sel];
        out.b[2u * i] = v & 0xffu;
        out.b[2u * i + 1u] = (v >> 8u) & 0xffu;
    }
    return out;
}

fn pmulhuw(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = a.b[2u * i] | (a.b[2u * i + 1u] << 8u);
        let y = b.b[2u * i] | (b.b[2u * i + 1u] << 8u);
        let r = (x * y) >> 16u;
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn pmullw(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = a.b[2u * i] | (a.b[2u * i + 1u] << 8u);
        let y = b.b[2u * i] | (b.b[2u * i + 1u] << 8u);
        let r = (x * y) & 0xffffu;
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn pmulhw(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = bitcast<i32>((a.b[2u * i] | (a.b[2u * i + 1u] << 8u)) << 16u) >> 16u;
        let y = bitcast<i32>((b.b[2u * i] | (b.b[2u * i + 1u] << 8u)) << 16u) >> 16u;
        let r = u32((x * y) >> 16) & 0xffffu;
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn psrlw(a: Mm, n: u32) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = a.b[2u * i] | (a.b[2u * i + 1u] << 8u);
        let r = x >> n;
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn psllw_words(a: Mm, n: u32) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = a.b[2u * i] | (a.b[2u * i + 1u] << 8u);
        let r = (x << n) & 0xffffu;
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn psllq(a: Mm, n: u32) -> Mm {
    var out: Mm;
    let byte_shift = n / 8u;
    for (var i = 0u; i < 8u; i++) {
        if (i >= byte_shift) { out.b[i] = a.b[i - byte_shift]; }
    }
    return out;
}

fn psubw(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = a.b[2u * i] | (a.b[2u * i + 1u] << 8u);
        let y = b.b[2u * i] | (b.b[2u * i + 1u] << 8u);
        let r = (x - y) & 0xffffu;
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn paddw(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = a.b[2u * i] | (a.b[2u * i + 1u] << 8u);
        let y = b.b[2u * i] | (b.b[2u * i + 1u] << 8u);
        let r = (x + y) & 0xffffu;
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn paddusw(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = a.b[2u * i] | (a.b[2u * i + 1u] << 8u);
        let y = b.b[2u * i] | (b.b[2u * i + 1u] << 8u);
        let r = min(x + y, 65535u);
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn psubusw(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        let x = a.b[2u * i] | (a.b[2u * i + 1u] << 8u);
        let y = b.b[2u * i] | (b.b[2u * i + 1u] << 8u);
        let r = select(x - y, 0u, x < y);
        out.b[2u * i] = r & 0xffu;
        out.b[2u * i + 1u] = (r >> 8u) & 0xffu;
    }
    return out;
}

fn paddusb(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 8u; i++) { out.b[i] = min(a.b[i] + b.b[i], 255u); }
    return out;
}

fn psubusb(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 8u; i++) { out.b[i] = select(a.b[i] - b.b[i], 0u, a.b[i] < b.b[i]); }
    return out;
}

fn pavgb(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 8u; i++) { out.b[i] = (a.b[i] + b.b[i] + 1u) >> 1u; }
    return out;
}

fn pxor(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 8u; i++) { out.b[i] = a.b[i] ^ b.b[i]; }
    return out;
}

fn packus_one(v: u32) -> u32 {
    let s = bitcast<i32>(v << 16u) >> 16;
    if (s < 0) { return 0u; }
    if (s > 255) { return 255u; }
    return u32(s);
}

fn packuswb(a: Mm, b: Mm) -> Mm {
    var out: Mm;
    for (var i = 0u; i < 4u; i++) {
        out.b[i] = packus_one(a.b[2u * i] | (a.b[2u * i + 1u] << 8u));
        out.b[i + 4u] = packus_one(b.b[2u * i] | (b.b[2u * i + 1u] << 8u));
    }
    return out;
}

fn table_t(mode: u32, d: i32, s: i32) -> i32 {
    return i32(engine_table_lookup(mode, u32(d) & 0xffu, u32(s) & 0xffu));
}

fn blend_scalar_t_byte(d: u32, s: u32, eff: i32, mode: u32) -> u32 {
    let t = table_t(mode, i32(d), i32(s));
    return u32(i32(d) + ((t - i32(d)) * eff >> 8)) & 0xffu;
}

fn lerp_byte(d: u32, s: u32, eff: i32) -> u32 {
    return u32(i32(d) + ((i32(s) - i32(d)) * eff >> 8)) & 0xffu;
}

fn k_normal_op_a_lt256(a: i32, ptr_off: u32) {
    var pos = 0u;
    var ptr = ptr_off & 7u;
    var rem = row_len;
    while (ptr != 0u && rem > 0u) {
        d_set(pos, lerp_byte(d_get(pos), s_get(pos), a));
        ptr = (ptr + 1u) & 7u;
        pos += 1u;
        rem -= 1u;
    }
    let qwords = rem >> 3u;
    let tail = rem & 7u;
    for (var q = 0u; q < qwords; q++) {
        let p = pos + q * 8u;
        if (a < 128) {
            let ecx = (((u32(a) << 16u) + u32(a)) << 8u);
            let mm6 = punpckldq(mm_from_u32(ecx));
            var mm0 = unpacklbw(mm_from_u32(dst_u32(p)), mm_zero());
            var mm2 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm_zero());
            var mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm_zero());
            var mm3 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm_zero());
            mm1 = psubw(mm1, mm0);
            mm1 = pmulhw(mm1, mm6);
            mm3 = psubw(mm3, mm2);
            mm3 = pmulhw(mm3, mm6);
            mm0 = paddw(mm0, mm1);
            mm2 = paddw(mm2, mm3);
            store_dst_mm(p, packuswb(mm0, mm2));
        } else if (a == 128) {
            store_dst_mm(p, pavgb(dst_slice8(p), src_slice8(p)));
        } else {
            let ebx = u32(256 - a);
            let ecx = ((ebx << 16u) + ebx) << 8u;
            let mm6 = punpckldq(mm_from_u32(ecx));
            var mm0 = unpacklbw(mm_from_u32(dst_u32(p)), mm_zero());
            var mm2 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm_zero());
            var mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm_zero());
            var mm3 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm_zero());
            mm0 = psubw(mm0, mm1);
            mm0 = pmulhw(mm0, mm6);
            mm2 = psubw(mm2, mm3);
            mm2 = pmulhw(mm2, mm6);
            mm1 = paddw(mm1, mm0);
            mm3 = paddw(mm3, mm2);
            store_dst_mm(p, packuswb(mm1, mm3));
        }
    }
    let p = pos + qwords * 8u;
    for (var i = p; i < p + tail; i++) {
        d_set(i, lerp_byte(d_get(i), s_get(i), a));
    }
}

fn k_normal_px_a_lt256(a: i32, ptr_off: u32, game: bool) {
    var pos = 0u;
    var ptr = ptr_off & 7u;
    var rem = i32(row_len);
    while ((ptr & 7u) != 0u && rem > 0) {
        let eff = (((i32(s_get(pos + 3u)) * a) >> 8) & 0xff) + 1;
        for (var c = 0u; c < 3u; c++) {
            d_set(pos + c, lerp_byte(d_get(pos + c), s_get(pos + c), eff));
        }
        ptr = (ptr + 4u) & 0xffu;
        pos += 4u;
        rem -= 4;
    }
    let qwords = u32(max(rem >> 3, 0));
    let tail = u32(rem & 7);
    let v = (((u32(a) << 16u) + u32(a)) << 8u);
    let mm6 = punpckldq(mm_from_u32(v));
    if (game) {
        let mm4 = punpckldq(mm_from_u32(0x00010001u));
        let mm5 = punpckldq(mm_from_u32(0x00ff00ffu));
        for (var q = 0u; q < qwords; q++) {
            let p = pos + q * 8u;
            var mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm_zero());
            var mm2 = pshufw(mm1, 0xffu);
            mm2 = pmulhuw(mm2, mm6);
            mm1 = psllq(mm1, 8u);
            var mm3 = mm2;
            mm3 = paddusw(mm3, mm4);
            mm1 = pmulhuw(mm1, mm3);
            var mm0 = unpacklbw(mm_from_u32(dst_u32(p)), mm_zero());
            mm0 = psllq(mm0, 8u);
            mm2 = pxor(mm2, mm5);
            mm2 = paddusw(mm2, mm4);
            mm0 = pmulhuw(mm0, mm2);
            mm0 = paddusb(mm0, mm1);
            var n1 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm_zero());
            var n2 = pshufw(n1, 0xffu);
            n2 = pmulhuw(n2, mm6);
            n1 = psllq(n1, 8u);
            var n3 = n2;
            n3 = paddusw(n3, mm4);
            n1 = pmulhuw(n1, n3);
            n2 = pxor(n2, mm5);
            n2 = paddusw(n2, mm4);
            var m3 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm_zero());
            m3 = psllq(m3, 8u);
            m3 = pmulhuw(m3, n2);
            m3 = paddusb(m3, n1);
            store_dst_mm(p, packuswb(mm0, m3));
        }
    } else {
        let mm5 = punpckldq(mm_from_u32(0x00ff00ffu));
        for (var q = 0u; q < qwords; q++) {
            let p = pos + q * 8u;
            var mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm_zero());
            var mm2 = pshufw(mm1, 0xffu);
            mm2 = pmulhuw(mm2, mm6);
            var mm0 = unpacklbw(mm_from_u32(dst_u32(p)), mm_zero());
            mm1 = psllq(mm1, 8u);
            mm1 = pmulhuw(mm1, mm2);
            mm0 = psllq(mm0, 8u);
            mm2 = pxor(mm2, mm5);
            mm0 = pmulhuw(mm0, mm2);
            mm0 = paddusb(mm0, mm1);
            var n4 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm_zero());
            var m3 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm_zero());
            var m1b = pshufw(n4, 0xffu);
            m1b = pmulhuw(m1b, mm6);
            n4 = psllq(n4, 8u);
            n4 = pmulhuw(n4, m1b);
            m3 = psllq(m3, 8u);
            m1b = pxor(m1b, mm5);
            m3 = pmulhuw(m3, m1b);
            m3 = paddusb(m3, n4);
            store_dst_mm(p, packuswb(mm0, m3));
        }
    }
    if (tail != 0u) {
        let idx0 = pos + qwords * 8u;
        let sa = i32(s_get(idx0 + 3u));
        let esi = ((((sa * a) >> 8) & 0xff) + 1) & 0xff;
        for (var c = 0u; c < 3u; c++) {
            d_set(idx0 + c, lerp_byte(d_get(idx0 + c), s_get(idx0 + c), esi));
        }
    }
}

fn k_normal_px_a_ge256_sdk(ptr_off: u32) {
    var pos = 0u;
    var ptr = ptr_off & 7u;
    var rem = i32(row_len);
    while ((ptr & 7u) != 0u && rem > 0) {
        let eff = i32(s_get(pos + 3u)) + 1;
        for (var c = 0u; c < 3u; c++) {
            d_set(pos + c, lerp_byte(d_get(pos + c), s_get(pos + c), eff));
        }
        ptr += 4u;
        pos += 4u;
        rem -= 4;
    }
    let qwords = u32(max(rem >> 3, 0));
    let tail = u32(rem & 7);
    let mm6 = punpckldq(mm_from_u32(0xff00ff00u));
    for (var q = 0u; q < qwords; q++) {
        let p = pos + q * 8u;
        let raw_s0 = mm_from_u32(src_u32(p));
        var mm2 = pshufw(raw_s0, 0x55u);
        var mm1 = unpacklbw(raw_s0, mm_zero());
        mm1 = pmulhuw(mm1, mm2);
        let raw_s1 = mm_from_u32(src_u32(p + 4u));
        var mm3_raw = raw_s1;
        var mm0 = unpacklbw(mm_from_u32(dst_u32(p)), mm_zero());
        mm2 = pxor(mm2, mm6);
        mm0 = pmulhuw(mm0, mm2);
        var mm2b = pshufw(raw_s1, 0x55u);
        mm3_raw = unpacklbw(mm3_raw, mm_zero());
        var mm3 = mm3_raw;
        mm3 = pmulhuw(mm3, mm2b);
        var mm5 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm_zero());
        mm2b = pxor(mm2b, mm6);
        mm5 = pmulhuw(mm5, mm2b);
        mm0 = paddusb(mm0, mm1);
        mm5 = paddusb(mm5, mm3);
        store_dst_mm(p, packuswb(mm0, mm5));
    }
    if (tail != 0u) {
        let idx0 = pos + qwords * 8u;
        let sa = i32(s_get(idx0 + 3u)) + 1;
        for (var c = 0u; c < 3u; c++) {
            d_set(idx0 + c, lerp_byte(d_get(idx0 + c), s_get(idx0 + c), sa));
        }
    }
}

fn k_normal_px_a_ge256_game(ptr_off: u32) {
    var pos = 0u;
    var ptr = ptr_off & 7u;
    var rem = i32(row_len);
    while ((ptr & 7u) != 0u && rem > 0) {
        let eff = i32(s_get(pos + 3u)) + 1;
        for (var c = 0u; c < 3u; c++) {
            d_set(pos + c, lerp_byte(d_get(pos + c), s_get(pos + c), eff));
        }
        ptr += 4u;
        pos += 4u;
        rem -= 4;
    }
    let qwords = u32(max(rem >> 3, 0));
    let tail = u32(rem & 7);
    let mm5 = punpckldq(mm_from_u32(0x00010001u));
    let mm6 = punpckldq(mm_from_u32(0x01010101u));
    var mm3 = mm_from_pair(row_mm3);
    for (var q = 0u; q < qwords; q++) {
        let p = pos + q * 8u;
        let mm4 = mm_zero();
        var mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm4);
        var mm2 = pshufw(mm1, 0xffu);
        mm1 = psllq(mm1, 8u);
        mm2 = paddusw(mm2, mm5);
        mm1 = pmulhuw(mm1, mm2);
        mm3 = unpacklbw(mm3, mm_from_u32(dst_u32(p)));
        let mm7 = psubusw(mm6, mm2);
        mm3 = pmulhuw(mm3, mm7);
        mm1 = paddusb(mm1, mm3);
        var m7 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm4);
        var m2b = pshufw(m7, 0xffu);
        m7 = psllq(m7, 8u);
        m2b = paddusw(m2b, mm5);
        m7 = pmulhuw(m7, m2b);
        mm3 = unpacklbw(mm3, mm_from_u32(dst_u32(p + 4u)));
        let m4b = psubusw(mm6, m2b);
        mm3 = pmulhuw(mm3, m4b);
        m7 = paddusb(m7, mm3);
        store_dst_mm(p, packuswb(mm1, m7));
    }
    row_mm3 = mm_as_pair(mm3);
    if (tail != 0u) {
        let idx0 = pos + qwords * 8u;
        let sa = i32(s_get(idx0 + 3u)) + 1;
        for (var c = 0u; c < 3u; c++) {
            d_set(idx0 + c, lerp_byte(d_get(idx0 + c), s_get(idx0 + c), sa));
        }
    }
}

fn k_copy_row() {
    for (var i = 0u; i < row_len; i++) { d_set(i, s_get(i)); }
}

fn k_add_401124(a: i32) {
    let qwords = row_len >> 3u;
    let tail = row_len & 7u;
    let v = ((u32(a) << 16u) + u32(a));
    let mm6 = punpckldq(mm_from_u32(v));
    for (var q = 0u; q < qwords; q++) {
        let p = q * 8u;
        let mm0 = dst_slice8(p);
        var mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm_zero());
        var mm2 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm_zero());
        mm1 = pmullw(mm1, mm6);
        mm2 = pmullw(mm2, mm6);
        mm1 = psrlw(mm1, 8u);
        mm2 = psrlw(mm2, 8u);
        let packed = packuswb(mm1, mm2);
        store_dst_mm(p, paddusb(mm0, packed));
    }
    let p = qwords * 8u;
    for (var i = p; i < p + tail; i++) {
        d_set(i, blend_scalar_t_byte(d_get(i), s_get(i), a, 1u));
    }
}

fn k_add_4011e4(ptr_off: u32) {
    var pos = 0u;
    var ptr = ptr_off & 7u;
    var rem = row_len;
    while ((ptr & 7u) != 0u && rem > 0u) {
        d_set(pos, blend_scalar_t_byte(d_get(pos), s_get(pos), 256, 1u));
        ptr = (ptr + 1u) & 7u;
        pos += 1u;
        rem -= 1u;
    }
    let qwords = rem >> 3u;
    let tail = rem & 7u;
    for (var q = 0u; q < qwords; q++) {
        let p = pos + q * 8u;
        store_dst_mm(p, paddusb(dst_slice8(p), src_slice8(p)));
    }
    let p = pos + qwords * 8u;
    for (var i = p; i < p + tail; i++) {
        d_set(i, blend_scalar_t_byte(d_get(i), s_get(i), 256, 1u));
    }
}

fn k_sub_414cc4(a: i32) {
    for (var i = 0u; i < row_len; i++) {
        d_set(i, blend_scalar_t_byte(d_get(i), s_get(i), a, 2u));
    }
}

fn k_sub_4029d0() {
    let qwords = row_len >> 3u;
    let tail = row_len & 7u;
    for (var q = 0u; q < qwords; q++) {
        let p = q * 8u;
        store_dst_mm(p, psubusb(src_slice8(p), dst_slice8(p)));
    }
    let p = qwords * 8u;
    for (var i = p; i < p + tail; i++) {
        d_set(i, u32(table_t(2u, i32(d_get(i)), i32(s_get(i)))));
    }
}

fn k_mul_4026a0() {
    let dwords = row_len >> 2u;
    let tail = row_len & 3u;
    let mm2 = punpckldq(mm_from_u32(0x00010001u));
    for (var d = 0u; d < dwords; d++) {
        let p = d * 4u;
        var mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm_zero());
        mm1 = paddusw(mm1, mm2);
        var mm0 = unpacklbw(mm_from_u32(dst_u32(p)), mm_zero());
        mm0 = psllq(mm0, 8u);
        mm0 = pmulhuw(mm0, mm1);
        let packed = packuswb(mm0, mm2);
        for (var i = 0u; i < 4u; i++) { d_set(p + i, packed.b[i]); }
    }
    let p = dwords * 4u;
    for (var i = p; i < p + tail; i++) {
        d_set(i, u32(table_t(3u, i32(d_get(i)), i32(s_get(i)))));
    }
}

fn k_px_scalar_table_row(a: i32, mode: u32, full: bool) {
    for (var px = 0u; px < row_len / 4u; px++) {
        let off = px * 4u;
        let sa = i32(s_get(off + 3u));
        var eff = a;
        if (full) { eff = sa + 1; } else { eff = (sa * a + a) >> 8; }
        for (var c = 0u; c < 3u; c++) {
            d_set(off + c, blend_scalar_t_byte(d_get(off + c), s_get(off + c), eff, mode));
        }
    }
}

fn k_op_scalar_table_row(a: i32, mode: u32, full: bool) {
    for (var i = 0u; i < row_len; i++) {
        let eff = select(a, 256, full);
        d_set(i, blend_scalar_t_byte(d_get(i), s_get(i), eff, mode));
    }
}

fn k_diff_415acc(a: i32) {
    for (var i = 0u; i < row_len; i++) {
        let d = i32(d_get(i));
        let s = i32(s_get(i));
        let t = table_t(8u, d, s) - d;
        let w = (t * a) / 256;
        d_set(i, u32(d + w) & 0xffu);
    }
}

fn k_linearburn_401b4c() {
    let qwords = row_len >> 3u;
    let tail = row_len & 7u;
    let mm6 = punpckldq(mm_from_u32(0x00ff00ffu));
    let mm7 = mm_zero();
    for (var q = 0u; q < qwords; q++) {
        let p = q * 8u;
        var mm0 = unpacklbw(mm_from_u32(dst_u32(p)), mm7);
        let mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm7);
        var mm2 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm7);
        let mm3 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm7);
        mm0 = paddusw(mm0, mm1);
        mm0 = psubusw(mm0, mm6);
        mm2 = paddusw(mm2, mm3);
        mm2 = psubusw(mm2, mm6);
        store_dst_mm(p, packuswb(mm0, mm2));
    }
    let start = qwords * 8u;
    for (var i = start; i < start + tail; i++) {
        d_set(i, u32(table_t(13u, i32(d_get(i)), i32(s_get(i)))));
    }
}

fn k_linearlight_401ccc() {
    let qwords = row_len >> 3u;
    let tail = row_len & 7u;
    let mm6 = mm_splat_word(0x0100u);
    let mm7 = mm_zero();
    for (var q = 0u; q < qwords; q++) {
        let p = q * 8u;
        let mm0 = unpacklbw(mm_from_u32(dst_u32(p)), mm7);
        let mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm7);
        var mm2 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm7);
        let mm3 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm7);
        let out_lo = psubusw(paddusw(mm0, psllw_words(mm1, 1u)), mm6);
        mm2 = paddusw(mm2, psllw_words(mm3, 1u));
        mm2 = psubusw(mm2, mm6);
        store_dst_mm(p, packuswb(out_lo, mm2));
    }
    let start = qwords * 8u;
    for (var i = start; i < start + tail; i++) {
        d_set(i, u32(table_t(17u, i32(d_get(i)), i32(s_get(i)))));
    }
}

fn mmx_screen_4028c4_loop() {
    let qwords = row_len >> 3u;
    let tail = row_len & 7u;
    let mm6 = punpckldq(mm_from_u32(0x00010001u));
    let mm7 = mm_zero();
    var mm0 = mm_zero();
    var mm2 = mm_zero();
    for (var q = 0u; q < qwords; q++) {
        let p = q * 8u;
        let mm4 = mm_from_u32(dst_u32(p));
        var mm1 = mm_from_u32(src_u32(p));
        mm0 = unpacklbw(mm0, mm4);
        mm1 = unpacklbw(mm1, mm7);
        mm1 = paddusw(mm1, mm6);
        mm0 = pmulhuw(mm0, mm1);
        var mm4b = mm4;
        mm4b = unpacklbw(mm4b, mm7);
        mm2 = unpacklbw(mm2, mm_from_u32(dst_u32(p + 4u)));
        var mm3 = mm_from_u32(src_u32(p + 4u));
        mm3 = unpacklbw(mm3, mm7);
        mm3 = paddusw(mm3, mm6);
        mm2 = pmulhuw(mm2, mm3);
        let mm5 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm7);
        mm1 = psubusw(mm1, mm0);
        mm3 = psubusw(mm3, mm2);
        mm1 = psubusw(mm1, mm6);
        mm3 = psubusw(mm3, mm6);
        mm1 = paddusw(mm1, mm4b);
        mm3 = paddusw(mm3, mm5);
        store_dst_mm(p, packuswb(mm1, mm3));
    }
    let p = qwords * 8u;
    for (var i = p; i < p + tail; i++) {
        d_set(i, u32(table_t(5u, i32(d_get(i)), i32(s_get(i)))));
    }
}

fn screen_full_840(game: bool) {
    let qwords = row_len >> 3u;
    let tail = row_len & 7u;
    if (game) {
        mmx_screen_4028c4_loop();
        return;
    }
    var loop_mm0 = mm_zero();
    var loop_mm2 = mm_zero();
    for (var q = 0u; q < qwords; q++) {
        let p = q * 8u;
        var mm0 = loop_mm0;
        var mm2 = loop_mm2;
        mm0 = unpacklbw(mm0, mm_from_u32(dst_u32(p)));
        mm2 = unpacklbw(mm2, mm_from_u32(dst_u32(p + 4u)));
        var mm1 = unpacklbw(mm_from_u32(src_u32(p)), mm_zero());
        var mm3 = unpacklbw(mm_from_u32(src_u32(p + 4u)), mm_zero());
        let mm4 = unpacklbw(mm_from_u32(dst_u32(p)), mm_zero());
        let mm5 = unpacklbw(mm_from_u32(dst_u32(p + 4u)), mm_zero());
        mm0 = pmulhuw(mm0, mm1);
        mm2 = pmulhuw(mm2, mm3);
        mm1 = psubusw(mm1, mm0);
        mm3 = psubusw(mm3, mm2);
        mm1 = paddusw(mm1, mm4);
        mm3 = paddusw(mm3, mm5);
        store_dst_mm(p, packuswb(mm1, mm3));
        loop_mm0 = mm0;
        loop_mm2 = mm2;
    }
    let p = qwords * 8u;
    for (var i = p; i < p + tail; i++) {
        d_set(i, u32(table_t(5u, i32(d_get(i)), i32(s_get(i)))));
    }
}

fn k_minmax_full_row(is_max: bool) {
    let qwords = row_len >> 3u;
    let tail = row_len & 7u;
    for (var q = 0u; q < qwords; q++) {
        let p = q * 8u;
        for (var b = 0u; b < 8u; b++) {
            let d = d_get(p + b);
            let s = s_get(p + b);
            d_set(p + b, select(min(d, s), max(d, s), is_max));
        }
    }
    let start = qwords * 8u;
    for (var i = start; i < start + tail; i++) {
        let m = select(7u, 6u, is_max);
        d_set(i, engine_table_lookup(m, d_get(i), s_get(i)));
    }
}



fn mask_transition_lut_entry(t: i32, ta: i32, layer_a: i32, m: i32) -> i32 {
    if (ta == 256) {
        let raw = select(256, 0, m < 256 - t);
        return (raw * layer_a) >> 8;
    }
    let half = ta >> 1;
    let base = (half * t) - (ta << 7) + t;
    let v = min(((m * ta) >> 1) + base, 255);
    return ((v + 1) * layer_a) >> 8;
}

fn bcast_pair_words(v: u32) -> array<u32, 2> {
    let b = (v << 16u) + v;
    return array<u32, 2>(b & 0xffffu, (b >> 16u) & 0xffffu);
}

fn mmx_w2_lane(m: u32, c16: u32, mm5w: array<u32, 2>, odd: bool) -> u32 {
    let prod = (m * c16) & 0xffffu;
    let base_w = mm5w[select(0u, 1u, odd)];
    let raw = (prod + base_w) & 0xffffu;
    let signed = bitcast<i32>(raw << 16u) >> 16;
    var sat = 0u;
    if (signed < 0) { sat = 0u; } else if (signed > 255) { sat = 255u; } else { sat = u32(signed); }
    return sat + 1u;
}

fn k_4030e4_row() {
    for (var px = 0u; px < row_len / 4u; px++) {
        let off = px * 4u;
        let w = row_lut[m_get(off)];
        if (w > 1) {
            for (var c = 0u; c < 3u; c++) {
                let d = i32(d_get(off + c));
                let s = i32(s_get(off + c));
                d_set(off + c, u32(d - (((d - s) * w) >> 8)) & 0xffu);
            }
        }
    }
}

fn k_402f40_row(t: i32, ta: i32) {
    if (ta == 256) {
        k_4030e4_row();
        return;
    }
    let bc = row_len;
    let qwords = bc >> 3u;
    let c16 = u32(ta >> 1) & 0xffffu;
    let base32 = u32(t + t * (ta >> 1) - (ta << 7));
    let mm5w = bcast_pair_words(base32);
    let mm6w = bcast_pair_words(c16);
    var mm1 = mm_from_pair(row_mm1);
    for (var q = 0u; q < qwords; q++) {
        let off_q = q * 8u;
        var out8: array<u32, 8>;
        for (var half = 0u; half < 2u; half++) {
            let bi = half * 4u;
            var w2: array<u32, 4>;
            for (var j = 0u; j < 4u; j++) {
                w2[j] = mmx_w2_lane(m_get(off_q + bi + j), mm6w[j % 2u], mm5w, (j % 2u) == 1u);
            }
            for (var j = 0u; j < 4u; j++) {
                var s_eff = s_get(off_q + bi + j) << 8u;
                if (half == 0u) {
                    s_eff = mm1.b[j] | (s_get(off_q + j) << 8u);
                }
                let d = d_get(off_q + bi + j);
                let v1 = ((s_eff * w2[j]) >> 16u) + d;
                let v2 = ((d << 8u) * w2[j]) >> 16u;
                let val = (v1 - v2) & 0xffffu;
                out8[bi + j] = packus_one(val);
            }
        }
        for (var j = 0u; j < 8u; j++) { d_set(off_q + j, out8[j]); }
        mm1 = mm_new_from_arr(out8);
    }
    let start = qwords * 8u;
    for (var off = start; off < start + (bc & 7u); off++) {
        let w = row_lut[m_get(off)];
        if (w > 1) {
            let d = i32(d_get(off));
            let s = i32(s_get(off));
            d_set(off, u32(d - (((d - s) * w) >> 8)) & 0xffu);
        }
    }
    row_mm1 = mm_as_pair(mm1);
}

fn mm_new_from_arr(b: array<u32, 8>) -> Mm {
    var m: Mm;
    m.b = b;
    return m;
}


