struct Mm {
    b0: u32,
    b1: u32,
    b2: u32,
    b3: u32,
    b4: u32,
    b5: u32,
    b6: u32,
    b7: u32,
};


struct U64Pair {
    lo: u32,
    hi: u32,
}

var<private> row_len: u32;
var<private> row_mm1: U64Pair;
var<private> row_mm3: U64Pair;
var<private> row_t: i32;
var<private> row_ta: i32;
var<private> row_layer_a: i32;

fn mm_zero() -> Mm {
    return Mm(0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u);
}

fn mm_from_u32(v: u32) -> Mm {
    return Mm(v & 0xffu, (v >> 8u) & 0xffu, (v >> 16u) & 0xffu, (v >> 24u) & 0xffu, 0u, 0u, 0u, 0u);
}

fn mm_from_pair(p: U64Pair) -> Mm {
    return Mm((p.lo >> (0u)) & 0xffu, (p.lo >> (8u)) & 0xffu, (p.lo >> (16u)) & 0xffu, (p.lo >> (24u)) & 0xffu, (p.hi >> (0u)) & 0xffu, (p.hi >> (8u)) & 0xffu, (p.hi >> (16u)) & 0xffu, (p.hi >> (24u)) & 0xffu);
}

fn mm_as_pair(m: Mm) -> U64Pair {
    return U64Pair((m.b0 << 0u) | (m.b1 << 8u) | (m.b2 << 16u) | (m.b3 << 24u), (m.b4 << 0u) | (m.b5 << 8u) | (m.b6 << 16u) | (m.b7 << 24u));
}

fn mm_splat_word(w: u32) -> Mm {
    return Mm(w & 0xffu, (w >> 8u) & 0xffu, w & 0xffu, (w >> 8u) & 0xffu, w & 0xffu, (w >> 8u) & 0xffu, w & 0xffu, (w >> 8u) & 0xffu);
}

fn dst_slice8(p: u32) -> Mm {
    return Mm(d_get(p + 0u), d_get(p + 1u), d_get(p + 2u), d_get(p + 3u), d_get(p + 4u), d_get(p + 5u), d_get(p + 6u), d_get(p + 7u));
}

fn src_slice8(p: u32) -> Mm {
    return Mm(s_get(p + 0u), s_get(p + 1u), s_get(p + 2u), s_get(p + 3u), s_get(p + 4u), s_get(p + 5u), s_get(p + 6u), s_get(p + 7u));
}

fn dst_u32(p: u32) -> u32 {
    return d_get(p) | (d_get(p + 1u) << 8u) | (d_get(p + 2u) << 16u) | (d_get(p + 3u) << 24u);
}

fn src_u32(p: u32) -> u32 {
    return s_get(p) | (s_get(p + 1u) << 8u) | (s_get(p + 2u) << 16u) | (s_get(p + 3u) << 24u);
}

fn store_dst_mm(p: u32, m: Mm) {
    d_set(p + 0u, m.b0);
    d_set(p + 1u, m.b1);
    d_set(p + 2u, m.b2);
    d_set(p + 3u, m.b3);
    d_set(p + 4u, m.b4);
    d_set(p + 5u, m.b5);
    d_set(p + 6u, m.b6);
    d_set(p + 7u, m.b7);
}

fn unpacklbw(a: Mm, b: Mm) -> Mm {
    return Mm(a.b0, b.b0, a.b1, b.b1, a.b2, b.b2, a.b3, b.b3);
}

fn punpckldq(a: Mm) -> Mm {
    return Mm(a.b0, a.b1, a.b2, a.b3, a.b0, a.b1, a.b2, a.b3);
}

fn pshufw(m: Mm, imm: u32) -> Mm {
    let w0 = select(select((m.b0 | (m.b1 << 8u)), (m.b2 | (m.b3 << 8u)), ((imm >> 0u) & 3u) == 1u), select((m.b4 | (m.b5 << 8u)), (m.b6 | (m.b7 << 8u)), ((imm >> 0u) & 3u) == 3u), ((imm >> 0u) & 3u) >= 2u);
    let w1 = select(select((m.b0 | (m.b1 << 8u)), (m.b2 | (m.b3 << 8u)), ((imm >> 2u) & 3u) == 1u), select((m.b4 | (m.b5 << 8u)), (m.b6 | (m.b7 << 8u)), ((imm >> 2u) & 3u) == 3u), ((imm >> 2u) & 3u) >= 2u);
    let w2 = select(select((m.b0 | (m.b1 << 8u)), (m.b2 | (m.b3 << 8u)), ((imm >> 4u) & 3u) == 1u), select((m.b4 | (m.b5 << 8u)), (m.b6 | (m.b7 << 8u)), ((imm >> 4u) & 3u) == 3u), ((imm >> 4u) & 3u) >= 2u);
    let w3 = select(select((m.b0 | (m.b1 << 8u)), (m.b2 | (m.b3 << 8u)), ((imm >> 6u) & 3u) == 1u), select((m.b4 | (m.b5 << 8u)), (m.b6 | (m.b7 << 8u)), ((imm >> 6u) & 3u) == 3u), ((imm >> 6u) & 3u) >= 2u);
    return Mm((w0 & 0xffu), ((w0 >> 8u) & 0xffu), (w1 & 0xffu), ((w1 >> 8u) & 0xffu), (w2 & 0xffu), ((w2 >> 8u) & 0xffu), (w3 & 0xffu), ((w3 >> 8u) & 0xffu));
}

fn pmulhuw(a: Mm, b: Mm) -> Mm {
    return Mm(((((a.b0 | (a.b1 << 8u)) * (b.b0 | (b.b1 << 8u))) >> 16u)) & 0xffu, (((((a.b0 | (a.b1 << 8u)) * (b.b0 | (b.b1 << 8u))) >> 16u)) >> 8u) & 0xffu, ((((a.b2 | (a.b3 << 8u)) * (b.b2 | (b.b3 << 8u))) >> 16u)) & 0xffu, (((((a.b2 | (a.b3 << 8u)) * (b.b2 | (b.b3 << 8u))) >> 16u)) >> 8u) & 0xffu, ((((a.b4 | (a.b5 << 8u)) * (b.b4 | (b.b5 << 8u))) >> 16u)) & 0xffu, (((((a.b4 | (a.b5 << 8u)) * (b.b4 | (b.b5 << 8u))) >> 16u)) >> 8u) & 0xffu, ((((a.b6 | (a.b7 << 8u)) * (b.b6 | (b.b7 << 8u))) >> 16u)) & 0xffu, (((((a.b6 | (a.b7 << 8u)) * (b.b6 | (b.b7 << 8u))) >> 16u)) >> 8u) & 0xffu);
}

fn pmullw(a: Mm, b: Mm) -> Mm {
    return Mm(((((a.b0 | (a.b1 << 8u)) * (b.b0 | (b.b1 << 8u))) & 0xffffu)) & 0xffu, (((((a.b0 | (a.b1 << 8u)) * (b.b0 | (b.b1 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b2 | (a.b3 << 8u)) * (b.b2 | (b.b3 << 8u))) & 0xffffu)) & 0xffu, (((((a.b2 | (a.b3 << 8u)) * (b.b2 | (b.b3 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b4 | (a.b5 << 8u)) * (b.b4 | (b.b5 << 8u))) & 0xffffu)) & 0xffu, (((((a.b4 | (a.b5 << 8u)) * (b.b4 | (b.b5 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b6 | (a.b7 << 8u)) * (b.b6 | (b.b7 << 8u))) & 0xffffu)) & 0xffu, (((((a.b6 | (a.b7 << 8u)) * (b.b6 | (b.b7 << 8u))) & 0xffffu)) >> 8u) & 0xffu);
}

fn pmulhw(a: Mm, b: Mm) -> Mm {
    let x0 = bitcast<i32>((a.b0 | (a.b1 << 8u)) << 16u) >> 16;
    let y0 = bitcast<i32>((b.b0 | (b.b1 << 8u)) << 16u) >> 16;
    let x1 = bitcast<i32>((a.b2 | (a.b3 << 8u)) << 16u) >> 16;
    let y1 = bitcast<i32>((b.b2 | (b.b3 << 8u)) << 16u) >> 16;
    let x2 = bitcast<i32>((a.b4 | (a.b5 << 8u)) << 16u) >> 16;
    let y2 = bitcast<i32>((b.b4 | (b.b5 << 8u)) << 16u) >> 16;
    let x3 = bitcast<i32>((a.b6 | (a.b7 << 8u)) << 16u) >> 16;
    let y3 = bitcast<i32>((b.b6 | (b.b7 << 8u)) << 16u) >> 16;
    return Mm(((u32((x0 * y0) >> 16) & 0xffffu) & 0xffu), (((u32((x0 * y0) >> 16) & 0xffffu)) >> 8u) & 0xffu, ((u32((x1 * y1) >> 16) & 0xffffu) & 0xffu), (((u32((x1 * y1) >> 16) & 0xffffu)) >> 8u) & 0xffu, ((u32((x2 * y2) >> 16) & 0xffffu) & 0xffu), (((u32((x2 * y2) >> 16) & 0xffffu)) >> 8u) & 0xffu, ((u32((x3 * y3) >> 16) & 0xffffu) & 0xffu), (((u32((x3 * y3) >> 16) & 0xffffu)) >> 8u) & 0xffu);
}

fn psrlw(a: Mm, n: u32) -> Mm {
    return Mm((((a.b0 | (a.b1 << 8u)) >> n) & 0xffu), (((a.b0 | (a.b1 << 8u)) >> n) >> 8u) & 0xffu, (((a.b2 | (a.b3 << 8u)) >> n) & 0xffu), (((a.b2 | (a.b3 << 8u)) >> n) >> 8u) & 0xffu, (((a.b4 | (a.b5 << 8u)) >> n) & 0xffu), (((a.b4 | (a.b5 << 8u)) >> n) >> 8u) & 0xffu, (((a.b6 | (a.b7 << 8u)) >> n) & 0xffu), (((a.b6 | (a.b7 << 8u)) >> n) >> 8u) & 0xffu);
}

fn psllw_words(a: Mm, n: u32) -> Mm {
    return Mm(((((a.b0 | (a.b1 << 8u)) << n) & 0xffffu) & 0xffu), ((((a.b0 | (a.b1 << 8u)) << n) & 0xffffu) >> 8u) & 0xffu, ((((a.b2 | (a.b3 << 8u)) << n) & 0xffffu) & 0xffu), ((((a.b2 | (a.b3 << 8u)) << n) & 0xffffu) >> 8u) & 0xffu, ((((a.b4 | (a.b5 << 8u)) << n) & 0xffffu) & 0xffu), ((((a.b4 | (a.b5 << 8u)) << n) & 0xffffu) >> 8u) & 0xffu, ((((a.b6 | (a.b7 << 8u)) << n) & 0xffffu) & 0xffu), ((((a.b6 | (a.b7 << 8u)) << n) & 0xffffu) >> 8u) & 0xffu);
}

fn psllq(a: Mm, n: u32) -> Mm {
    let byte_shift = n / 8u;
    if (n == 0u) { return a; }
    if (n == 8u) { return Mm(0u, a.b0, a.b1, a.b2, a.b3, a.b4, a.b5, a.b6); }
    if (n == 16u) { return Mm(0u, 0u, a.b0, a.b1, a.b2, a.b3, a.b4, a.b5); }
    if (n == 24u) { return Mm(0u, 0u, 0u, a.b0, a.b1, a.b2, a.b3, a.b4); }
    if (n == 32u) { return Mm(0u, 0u, 0u, 0u, a.b0, a.b1, a.b2, a.b3); }
    let r0 = select(0u, a.b0, byte_shift == 0u);
    let r1 = select(select(0u, a.b1, byte_shift == 0u), a.b0, byte_shift == 1u);
    let r2 = select(select(select(0u, a.b2, byte_shift == 0u), a.b1, byte_shift == 1u), a.b0, byte_shift == 2u);
    let r3 = select(select(select(select(0u, a.b3, byte_shift == 0u), a.b2, byte_shift == 1u), a.b1, byte_shift == 2u), a.b0, byte_shift == 3u);
    let r4 = select(select(select(select(select(0u, a.b4, byte_shift == 0u), a.b3, byte_shift == 1u), a.b2, byte_shift == 2u), a.b1, byte_shift == 3u), a.b0, byte_shift == 4u);
    let r5 = select(select(select(select(select(select(0u, a.b5, byte_shift == 0u), a.b4, byte_shift == 1u), a.b3, byte_shift == 2u), a.b2, byte_shift == 3u), a.b1, byte_shift == 4u), a.b0, byte_shift == 5u);
    let r6 = select(select(select(select(select(select(select(0u, a.b6, byte_shift == 0u), a.b5, byte_shift == 1u), a.b4, byte_shift == 2u), a.b3, byte_shift == 3u), a.b2, byte_shift == 4u), a.b1, byte_shift == 5u), a.b0, byte_shift == 6u);
    let r7 = select(select(select(select(select(select(select(select(0u, a.b7, byte_shift == 0u), a.b6, byte_shift == 1u), a.b5, byte_shift == 2u), a.b4, byte_shift == 3u), a.b3, byte_shift == 4u), a.b2, byte_shift == 5u), a.b1, byte_shift == 6u), a.b0, byte_shift == 7u);
    return Mm(r0, r1, r2, r3, r4, r5, r6, r7);
}

fn psubw(a: Mm, b: Mm) -> Mm {
    return Mm(((((a.b0 | (a.b1 << 8u)) - (b.b0 | (b.b1 << 8u))) & 0xffffu)) & 0xffu, (((((a.b0 | (a.b1 << 8u)) - (b.b0 | (b.b1 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b2 | (a.b3 << 8u)) - (b.b2 | (b.b3 << 8u))) & 0xffffu)) & 0xffu, (((((a.b2 | (a.b3 << 8u)) - (b.b2 | (b.b3 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b4 | (a.b5 << 8u)) - (b.b4 | (b.b5 << 8u))) & 0xffffu)) & 0xffu, (((((a.b4 | (a.b5 << 8u)) - (b.b4 | (b.b5 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b6 | (a.b7 << 8u)) - (b.b6 | (b.b7 << 8u))) & 0xffffu)) & 0xffu, (((((a.b6 | (a.b7 << 8u)) - (b.b6 | (b.b7 << 8u))) & 0xffffu)) >> 8u) & 0xffu);
}

fn paddw(a: Mm, b: Mm) -> Mm {
    return Mm(((((a.b0 | (a.b1 << 8u)) + (b.b0 | (b.b1 << 8u))) & 0xffffu)) & 0xffu, (((((a.b0 | (a.b1 << 8u)) + (b.b0 | (b.b1 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b2 | (a.b3 << 8u)) + (b.b2 | (b.b3 << 8u))) & 0xffffu)) & 0xffu, (((((a.b2 | (a.b3 << 8u)) + (b.b2 | (b.b3 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b4 | (a.b5 << 8u)) + (b.b4 | (b.b5 << 8u))) & 0xffffu)) & 0xffu, (((((a.b4 | (a.b5 << 8u)) + (b.b4 | (b.b5 << 8u))) & 0xffffu)) >> 8u) & 0xffu, ((((a.b6 | (a.b7 << 8u)) + (b.b6 | (b.b7 << 8u))) & 0xffffu)) & 0xffu, (((((a.b6 | (a.b7 << 8u)) + (b.b6 | (b.b7 << 8u))) & 0xffffu)) >> 8u) & 0xffu);
}

fn paddusw(a: Mm, b: Mm) -> Mm {
    return Mm((min((a.b0 | (a.b1 << 8u)) + (b.b0 | (b.b1 << 8u)), 65535u)) & 0xffu, ((min((a.b0 | (a.b1 << 8u)) + (b.b0 | (b.b1 << 8u)), 65535u)) >> 8u) & 0xffu, (min((a.b2 | (a.b3 << 8u)) + (b.b2 | (b.b3 << 8u)), 65535u)) & 0xffu, ((min((a.b2 | (a.b3 << 8u)) + (b.b2 | (b.b3 << 8u)), 65535u)) >> 8u) & 0xffu, (min((a.b4 | (a.b5 << 8u)) + (b.b4 | (b.b5 << 8u)), 65535u)) & 0xffu, ((min((a.b4 | (a.b5 << 8u)) + (b.b4 | (b.b5 << 8u)), 65535u)) >> 8u) & 0xffu, (min((a.b6 | (a.b7 << 8u)) + (b.b6 | (b.b7 << 8u)), 65535u)) & 0xffu, ((min((a.b6 | (a.b7 << 8u)) + (b.b6 | (b.b7 << 8u)), 65535u)) >> 8u) & 0xffu);
}

fn psubusw(a: Mm, b: Mm) -> Mm {
    return Mm((select((a.b0 | (a.b1 << 8u)) - (b.b0 | (b.b1 << 8u)), 0u, (a.b0 | (a.b1 << 8u)) < (b.b0 | (b.b1 << 8u)))) & 0xffu, ((select((a.b0 | (a.b1 << 8u)) - (b.b0 | (b.b1 << 8u)), 0u, (a.b0 | (a.b1 << 8u)) < (b.b0 | (b.b1 << 8u)))) >> 8u) & 0xffu, (select((a.b2 | (a.b3 << 8u)) - (b.b2 | (b.b3 << 8u)), 0u, (a.b2 | (a.b3 << 8u)) < (b.b2 | (b.b3 << 8u)))) & 0xffu, ((select((a.b2 | (a.b3 << 8u)) - (b.b2 | (b.b3 << 8u)), 0u, (a.b2 | (a.b3 << 8u)) < (b.b2 | (b.b3 << 8u)))) >> 8u) & 0xffu, (select((a.b4 | (a.b5 << 8u)) - (b.b4 | (b.b5 << 8u)), 0u, (a.b4 | (a.b5 << 8u)) < (b.b4 | (b.b5 << 8u)))) & 0xffu, ((select((a.b4 | (a.b5 << 8u)) - (b.b4 | (b.b5 << 8u)), 0u, (a.b4 | (a.b5 << 8u)) < (b.b4 | (b.b5 << 8u)))) >> 8u) & 0xffu, (select((a.b6 | (a.b7 << 8u)) - (b.b6 | (b.b7 << 8u)), 0u, (a.b6 | (a.b7 << 8u)) < (b.b6 | (b.b7 << 8u)))) & 0xffu, ((select((a.b6 | (a.b7 << 8u)) - (b.b6 | (b.b7 << 8u)), 0u, (a.b6 | (a.b7 << 8u)) < (b.b6 | (b.b7 << 8u)))) >> 8u) & 0xffu);
}

fn paddusb(a: Mm, b: Mm) -> Mm {
    return Mm(min(a.b0 + b.b0, 255u), min(a.b1 + b.b1, 255u), min(a.b2 + b.b2, 255u), min(a.b3 + b.b3, 255u), min(a.b4 + b.b4, 255u), min(a.b5 + b.b5, 255u), min(a.b6 + b.b6, 255u), min(a.b7 + b.b7, 255u));
}

fn psubusb(a: Mm, b: Mm) -> Mm {
    return Mm(select(a.b0 - b.b0, 0u, a.b0 < b.b0), select(a.b1 - b.b1, 0u, a.b1 < b.b1), select(a.b2 - b.b2, 0u, a.b2 < b.b2), select(a.b3 - b.b3, 0u, a.b3 < b.b3), select(a.b4 - b.b4, 0u, a.b4 < b.b4), select(a.b5 - b.b5, 0u, a.b5 < b.b5), select(a.b6 - b.b6, 0u, a.b6 < b.b6), select(a.b7 - b.b7, 0u, a.b7 < b.b7));
}

fn pavgb(a: Mm, b: Mm) -> Mm {
    return Mm(((a.b0 + b.b0 + 1u) >> 1u), ((a.b1 + b.b1 + 1u) >> 1u), ((a.b2 + b.b2 + 1u) >> 1u), ((a.b3 + b.b3 + 1u) >> 1u), ((a.b4 + b.b4 + 1u) >> 1u), ((a.b5 + b.b5 + 1u) >> 1u), ((a.b6 + b.b6 + 1u) >> 1u), ((a.b7 + b.b7 + 1u) >> 1u));
}

fn pxor(a: Mm, b: Mm) -> Mm {
    return Mm((a.b0 ^ b.b0), (a.b1 ^ b.b1), (a.b2 ^ b.b2), (a.b3 ^ b.b3), (a.b4 ^ b.b4), (a.b5 ^ b.b5), (a.b6 ^ b.b6), (a.b7 ^ b.b7));
}

fn packus_one(v: u32) -> u32 {
    let s = bitcast<i32>(v << 16u) >> 16;
    if (s < 0) { return 0u; }
    if (s > 255) { return 255u; }
    return u32(s);
}

fn packuswb(a: Mm, b: Mm) -> Mm {
    return Mm(packus_one((a.b0 | (a.b1 << 8u))), packus_one((a.b2 | (a.b3 << 8u))), packus_one((a.b4 | (a.b5 << 8u))), packus_one((a.b6 | (a.b7 << 8u))), packus_one((b.b0 | (b.b1 << 8u))), packus_one((b.b2 | (b.b3 << 8u))), packus_one((b.b4 | (b.b5 << 8u))), packus_one((b.b6 | (b.b7 << 8u))));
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
        d_set(p, packed.b0); d_set(p + 1u, packed.b1); d_set(p + 2u, packed.b2); d_set(p + 3u, packed.b3);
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

fn mmx_w2_lane(m: u32, c16: u32, w0: u32, w1: u32, odd: bool) -> u32 {
    let prod = (m * c16) & 0xffffu;
    let base_w = select(w0, w1, odd);
    let raw = (prod + base_w) & 0xffffu;
    let signed = bitcast<i32>(raw << 16u) >> 16;
    var sat = 0u;
    if (signed < 0) { sat = 0u; } else if (signed > 255) { sat = 255u; } else { sat = u32(signed); }
    return sat + 1u;
}

fn k_4030e4_row() {
    for (var px = 0u; px < row_len / 4u; px++) {
        let off = px * 4u;
        let w = mask_transition_lut_entry(row_t, row_ta, row_layer_a, i32(m_get(off)));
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
    var mm1 = mm_from_pair(row_mm1);
    let b32_5 = (u32(t + t * (ta >> 1) - (ta << 7)) << 16u) + u32(t + t * (ta >> 1) - (ta << 7));
    let mm5w0 = b32_5 & 0xffffu;
    let mm5w1 = (b32_5 >> 16u) & 0xffffu;
    let mm6w0 = u32(ta >> 1) & 0xffffu;
    let mm6w1 = mm6w0;
    for (var q = 0u; q < qwords; q++) {
        let off_q = q * 8u;
        let c0 = mmx_w2_lane(m_get(off_q + 0u), mm6w0, mm5w0, mm5w1, false);
        let c1 = mmx_w2_lane(m_get(off_q + 1u), mm6w1, mm5w0, mm5w1, true);
        let c2 = mmx_w2_lane(m_get(off_q + 2u), mm6w0, mm5w0, mm5w1, false);
        let c3 = mmx_w2_lane(m_get(off_q + 3u), mm6w1, mm5w0, mm5w1, true);
        let c4 = mmx_w2_lane(m_get(off_q + 4u), mm6w0, mm5w0, mm5w1, false);
        let c5 = mmx_w2_lane(m_get(off_q + 5u), mm6w1, mm5w0, mm5w1, true);
        let c6 = mmx_w2_lane(m_get(off_q + 6u), mm6w0, mm5w0, mm5w1, false);
        let c7 = mmx_w2_lane(m_get(off_q + 7u), mm6w1, mm5w0, mm5w1, true);
        let v0_1 = (((mm1.b0 | (s_get(off_q + 0u) << 8u)) * c0) >> 16u) + d_get(off_q + 0u);
        let v0_2 = ((d_get(off_q + 0u) << 8u) * c0) >> 16u;
        let o0 = packus_one((v0_1 - v0_2) & 0xffffu);
        d_set(off_q + 0u, o0);
        let v1_1 = (((mm1.b1 | (s_get(off_q + 1u) << 8u)) * c1) >> 16u) + d_get(off_q + 1u);
        let v1_2 = ((d_get(off_q + 1u) << 8u) * c1) >> 16u;
        let o1 = packus_one((v1_1 - v1_2) & 0xffffu);
        d_set(off_q + 1u, o1);
        let v2_1 = (((mm1.b2 | (s_get(off_q + 2u) << 8u)) * c2) >> 16u) + d_get(off_q + 2u);
        let v2_2 = ((d_get(off_q + 2u) << 8u) * c2) >> 16u;
        let o2 = packus_one((v2_1 - v2_2) & 0xffffu);
        d_set(off_q + 2u, o2);
        let v3_1 = (((mm1.b3 | (s_get(off_q + 3u) << 8u)) * c3) >> 16u) + d_get(off_q + 3u);
        let v3_2 = ((d_get(off_q + 3u) << 8u) * c3) >> 16u;
        let o3 = packus_one((v3_1 - v3_2) & 0xffffu);
        d_set(off_q + 3u, o3);
        let v4_1 = (((s_get(off_q + 4u) << 8u) * c4) >> 16u) + d_get(off_q + 4u);
        let v4_2 = ((d_get(off_q + 4u) << 8u) * c4) >> 16u;
        let o4 = packus_one((v4_1 - v4_2) & 0xffffu);
        d_set(off_q + 4u, o4);
        let v5_1 = (((s_get(off_q + 5u) << 8u) * c5) >> 16u) + d_get(off_q + 5u);
        let v5_2 = ((d_get(off_q + 5u) << 8u) * c5) >> 16u;
        let o5 = packus_one((v5_1 - v5_2) & 0xffffu);
        d_set(off_q + 5u, o5);
        let v6_1 = (((s_get(off_q + 6u) << 8u) * c6) >> 16u) + d_get(off_q + 6u);
        let v6_2 = ((d_get(off_q + 6u) << 8u) * c6) >> 16u;
        let o6 = packus_one((v6_1 - v6_2) & 0xffffu);
        d_set(off_q + 6u, o6);
        let v7_1 = (((s_get(off_q + 7u) << 8u) * c7) >> 16u) + d_get(off_q + 7u);
        let v7_2 = ((d_get(off_q + 7u) << 8u) * c7) >> 16u;
        let o7 = packus_one((v7_1 - v7_2) & 0xffffu);
        d_set(off_q + 7u, o7);
        mm1 = Mm(o0, o1, o2, o3, o4, o5, o6, o7);
    }
    let start = qwords * 8u;
    for (var off = start; off < start + (bc & 7u); off++) {
        let w = mask_transition_lut_entry(row_t, row_ta, row_layer_a, i32(m_get(off)));
        if (w > 1) {
            let d = i32(d_get(off));
            let s = i32(s_get(off));
            d_set(off, u32(d - (((d - s) * w) >> 8)) & 0xffu);
        }
    }
    row_mm1 = mm_as_pair(mm1);
}




