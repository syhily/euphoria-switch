struct Mm {
    b0: u32,
    b1: u32,
    b2: u32,
    b3: u32,
    b4: u32,
    b5: u32,
    b6: u32,
    b7: u32,
}

fn mm_zero() -> Mm { return Mm(0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u); }

fn mm_from_u32(v: u32) -> Mm {
    return Mm(v & 0xffu, (v >> 8u) & 0xffu, (v >> 16u) & 0xffu, (v >> 24u) & 0xffu, 0u, 0u, 0u, 0u);
}

fn mm_lo_u32(m: Mm) -> u32 {
    return (m.b0 & 0xffu) | ((m.b1 & 0xffu) << 8u) | ((m.b2 & 0xffu) << 16u) | ((m.b3 & 0xffu) << 24u);
}

fn mm_hi_u32(m: Mm) -> u32 {
    return (m.b4 & 0xffu) | ((m.b5 & 0xffu) << 8u) | ((m.b6 & 0xffu) << 16u) | ((m.b7 & 0xffu) << 24u);
}

fn mm_from_pair(p: vec2<u32>) -> Mm {
    return Mm((p.x >> 0u) & 0xffu, (p.x >> 8u) & 0xffu, (p.x >> 16u) & 0xffu, (p.x >> 24u) & 0xffu,
              (p.y >> 0u) & 0xffu, (p.y >> 8u) & 0xffu, (p.y >> 16u) & 0xffu, (p.y >> 24u) & 0xffu);
}

fn mm_as_pair(m: Mm) -> vec2<u32> {
    return vec2<u32>(mm_lo_u32(m), mm_hi_u32(m));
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
    let w0 = ((a.b0 | (a.b1 << 8u)) * (b.b0 | (b.b1 << 8u))) >> 16u;
    let w1 = ((a.b2 | (a.b3 << 8u)) * (b.b2 | (b.b3 << 8u))) >> 16u;
    let w2 = ((a.b4 | (a.b5 << 8u)) * (b.b4 | (b.b5 << 8u))) >> 16u;
    let w3 = ((a.b6 | (a.b7 << 8u)) * (b.b6 | (b.b7 << 8u))) >> 16u;
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn pmullw(a: Mm, b: Mm) -> Mm {
    let w0 = ((a.b0 | (a.b1 << 8u)) * (b.b0 | (b.b1 << 8u))) & 0xffffu;
    let w1 = ((a.b2 | (a.b3 << 8u)) * (b.b2 | (b.b3 << 8u))) & 0xffffu;
    let w2 = ((a.b4 | (a.b5 << 8u)) * (b.b4 | (b.b5 << 8u))) & 0xffffu;
    let w3 = ((a.b6 | (a.b7 << 8u)) * (b.b6 | (b.b7 << 8u))) & 0xffffu;
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn pmulhw(a: Mm, b: Mm) -> Mm {
    let w0 = u32((bitcast<i32>((a.b0 | (a.b1 << 8u)) << 16u) >> 16) * (bitcast<i32>((b.b0 | (b.b1 << 8u)) << 16u) >> 16) >> 16) & 0xffffu;
    let w1 = u32((bitcast<i32>((a.b2 | (a.b3 << 8u)) << 16u) >> 16) * (bitcast<i32>((b.b2 | (b.b3 << 8u)) << 16u) >> 16) >> 16) & 0xffffu;
    let w2 = u32((bitcast<i32>((a.b4 | (a.b5 << 8u)) << 16u) >> 16) * (bitcast<i32>((b.b4 | (b.b5 << 8u)) << 16u) >> 16) >> 16) & 0xffffu;
    let w3 = u32((bitcast<i32>((a.b6 | (a.b7 << 8u)) << 16u) >> 16) * (bitcast<i32>((b.b6 | (b.b7 << 8u)) << 16u) >> 16) >> 16) & 0xffffu;
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn psrlw8(a: Mm) -> Mm {
    let w0 = (a.b0 | (a.b1 << 8u)) >> 8u;
    let w1 = (a.b2 | (a.b3 << 8u)) >> 8u;
    let w2 = (a.b4 | (a.b5 << 8u)) >> 8u;
    let w3 = (a.b6 | (a.b7 << 8u)) >> 8u;
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn psllw1(a: Mm) -> Mm {
    let w0 = ((a.b0 | (a.b1 << 8u)) << 1u) & 0xffffu;
    let w1 = ((a.b2 | (a.b3 << 8u)) << 1u) & 0xffffu;
    let w2 = ((a.b4 | (a.b5 << 8u)) << 1u) & 0xffffu;
    let w3 = ((a.b6 | (a.b7 << 8u)) << 1u) & 0xffffu;
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn psllq8(a: Mm) -> Mm {
    return Mm(0u, a.b0, a.b1, a.b2, a.b3, a.b4, a.b5, a.b6);
}

fn psubw(a: Mm, b: Mm) -> Mm {
    let w0 = ((a.b0 | (a.b1 << 8u)) - (b.b0 | (b.b1 << 8u))) & 0xffffu;
    let w1 = ((a.b2 | (a.b3 << 8u)) - (b.b2 | (b.b3 << 8u))) & 0xffffu;
    let w2 = ((a.b4 | (a.b5 << 8u)) - (b.b4 | (b.b5 << 8u))) & 0xffffu;
    let w3 = ((a.b6 | (a.b7 << 8u)) - (b.b6 | (b.b7 << 8u))) & 0xffffu;
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn paddw(a: Mm, b: Mm) -> Mm {
    let w0 = ((a.b0 | (a.b1 << 8u)) + (b.b0 | (b.b1 << 8u))) & 0xffffu;
    let w1 = ((a.b2 | (a.b3 << 8u)) + (b.b2 | (b.b3 << 8u))) & 0xffffu;
    let w2 = ((a.b4 | (a.b5 << 8u)) + (b.b4 | (b.b5 << 8u))) & 0xffffu;
    let w3 = ((a.b6 | (a.b7 << 8u)) + (b.b6 | (b.b7 << 8u))) & 0xffffu;
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn paddusw(a: Mm, b: Mm) -> Mm {
    let w0 = min((a.b0 | (a.b1 << 8u)) + (b.b0 | (b.b1 << 8u)), 65535u);
    let w1 = min((a.b2 | (a.b3 << 8u)) + (b.b2 | (b.b3 << 8u)), 65535u);
    let w2 = min((a.b4 | (a.b5 << 8u)) + (b.b4 | (b.b5 << 8u)), 65535u);
    let w3 = min((a.b6 | (a.b7 << 8u)) + (b.b6 | (b.b7 << 8u)), 65535u);
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn psubusw(a: Mm, b: Mm) -> Mm {
    let w0 = select(0u, (a.b0 | (a.b1 << 8u)) - (b.b0 | (b.b1 << 8u)), (a.b0 | (a.b1 << 8u)) >= (b.b0 | (b.b1 << 8u)));
    let w1 = select(0u, (a.b2 | (a.b3 << 8u)) - (b.b2 | (b.b3 << 8u)), (a.b2 | (a.b3 << 8u)) >= (b.b2 | (b.b3 << 8u)));
    let w2 = select(0u, (a.b4 | (a.b5 << 8u)) - (b.b4 | (b.b5 << 8u)), (a.b4 | (a.b5 << 8u)) >= (b.b4 | (b.b5 << 8u)));
    let w3 = select(0u, (a.b6 | (a.b7 << 8u)) - (b.b6 | (b.b7 << 8u)), (a.b6 | (a.b7 << 8u)) >= (b.b6 | (b.b7 << 8u)));
    return Mm((w0) & 0xffu, ((w0) >> 8u) & 0xffu, (w1) & 0xffu, ((w1) >> 8u) & 0xffu, (w2) & 0xffu, ((w2) >> 8u) & 0xffu, (w3) & 0xffu, ((w3) >> 8u) & 0xffu);
}

fn pxor(a: Mm, b: Mm) -> Mm {
    return Mm(a.b0 ^ b.b0, a.b1 ^ b.b1, a.b2 ^ b.b2, a.b3 ^ b.b3, a.b4 ^ b.b4, a.b5 ^ b.b5, a.b6 ^ b.b6, a.b7 ^ b.b7);
}

fn pavgb(a: Mm, b: Mm) -> Mm {
    return Mm((a.b0 + b.b0 + 1u) >> 1u, (a.b1 + b.b1 + 1u) >> 1u, (a.b2 + b.b2 + 1u) >> 1u, (a.b3 + b.b3 + 1u) >> 1u,
              (a.b4 + b.b4 + 1u) >> 1u, (a.b5 + b.b5 + 1u) >> 1u, (a.b6 + b.b6 + 1u) >> 1u, (a.b7 + b.b7 + 1u) >> 1u);
}

fn paddusb(a: Mm, b: Mm) -> Mm {
    return Mm(min(a.b0 + b.b0, 255u), min(a.b1 + b.b1, 255u), min(a.b2 + b.b2, 255u), min(a.b3 + b.b3, 255u),
              min(a.b4 + b.b4, 255u), min(a.b5 + b.b5, 255u), min(a.b6 + b.b6, 255u), min(a.b7 + b.b7, 255u));
}

fn psubusb(a: Mm, b: Mm) -> Mm {
    return Mm(select(0u, a.b0 - b.b0, a.b0 >= b.b0), select(0u, a.b1 - b.b1, a.b1 >= b.b1),
              select(0u, a.b2 - b.b2, a.b2 >= b.b2), select(0u, a.b3 - b.b3, a.b3 >= b.b3),
              select(0u, a.b4 - b.b4, a.b4 >= b.b4), select(0u, a.b5 - b.b5, a.b5 >= b.b5),
              select(0u, a.b6 - b.b6, a.b6 >= b.b6), select(0u, a.b7 - b.b7, a.b7 >= b.b7));
}

fn packus_one(v: u32) -> u32 {
    let s = bitcast<i32>(v << 16u) >> 16;
    return u32(clamp(s, 0, 255));
}

fn packuswb(a: Mm, b: Mm) -> Mm {
    return Mm(packus_one(a.b0 | (a.b1 << 8u)), packus_one(a.b2 | (a.b3 << 8u)), packus_one(a.b4 | (a.b5 << 8u)), packus_one(a.b6 | (a.b7 << 8u)),
              packus_one(b.b0 | (b.b1 << 8u)), packus_one(b.b2 | (b.b3 << 8u)), packus_one(b.b4 | (b.b5 << 8u)), packus_one(b.b6 | (b.b7 << 8u)));
}

fn lerp_byte(d: u32, s: u32, eff: i32) -> u32 {
    return u32(i32(d) + ((i32(s) - i32(d)) * eff >> 8)) & 0xffu;
}

fn table_t(mode: u32, d: i32, s: i32) -> i32 {
    return i32(engine_table_lookup(mode, u32(d) & 0xffu, u32(s) & 0xffu));
}

fn blend_scalar_t_byte(d: u32, s: u32, eff: i32, mode: u32) -> u32 {
    let t = table_t(mode, i32(d), i32(s));
    return u32(i32(d) + ((t - i32(d)) * eff >> 8)) & 0xffu;
}


struct Carry {
    mm1: vec2<u32>,
    mm3: vec2<u32>,
    l0: vec2<u32>,
    l2: vec2<u32>,
}

struct QwOut {
    val: Mm,
    carry: Carry,
}

fn pack_px(r: u32, g: u32, b: u32, a: u32) -> u32 {
    return (r & 0xffu) | ((g & 0xffu) << 8u) | ((b & 0xffu) << 16u) | ((a & 0xffu) << 24u);
}

fn px_b0(p: u32) -> u32 { return p & 0xffu; }
fn px_b1(p: u32) -> u32 { return (p >> 8u) & 0xffu; }
fn px_b2(p: u32) -> u32 { return (p >> 16u) & 0xffu; }
fn px_b3(p: u32) -> u32 { return (p >> 24u) & 0xffu; }

fn px_from_mm_lo(m: Mm) -> u32 { return pack_px(m.b0, m.b1, m.b2, m.b3); }
fn px_from_mm_hi(m: Mm) -> u32 { return pack_px(m.b4, m.b5, m.b6, m.b7); }

fn lerp_px(d: u32, s: u32, eff: i32) -> u32 {
    return pack_px(
        lerp_byte(px_b0(d), px_b0(s), eff),
        lerp_byte(px_b1(d), px_b1(s), eff),
        lerp_byte(px_b2(d), px_b2(s), eff),
        px_b3(d),
    );
}

fn blend_px(d: u32, s: u32, eff: i32, mode: u32) -> u32 {
    return pack_px(
        blend_scalar_t_byte(px_b0(d), px_b0(s), eff, mode),
        blend_scalar_t_byte(px_b1(d), px_b1(s), eff, mode),
        blend_scalar_t_byte(px_b2(d), px_b2(s), eff, mode),
        px_b3(d),
    );
}

fn qw_normal_op_lt256(d: Mm, s: Mm, a: i32) -> Mm {
    let mm0 = unpacklbw(mm_from_u32(mm_lo_u32(d)), mm_zero());
    let mm2 = unpacklbw(mm_from_u32(mm_hi_u32(d)), mm_zero());
    let mm1 = unpacklbw(mm_from_u32(mm_lo_u32(s)), mm_zero());
    let mm3 = unpacklbw(mm_from_u32(mm_hi_u32(s)), mm_zero());
    if (a < 128) {
        let mm6 = punpckldq(mm_from_u32(((u32(a) << 16u) + u32(a)) << 8u));
        return packuswb(paddw(mm0, pmulhw(psubw(mm1, mm0), mm6)), paddw(mm2, pmulhw(psubw(mm3, mm2), mm6)));
    } else if (a == 128) {
        return pavgb(d, s);
    } else {
        let ebx = u32(256 - a);
        let mm6b = punpckldq(mm_from_u32(((ebx << 16u) + ebx) << 8u));
        return packuswb(paddw(mm1, pmulhw(psubw(mm0, mm1), mm6b)), paddw(mm3, pmulhw(psubw(mm2, mm3), mm6b)));
    }
}

fn qw_px_lt256(d: Mm, s: Mm, a: i32, game: bool) -> Mm {
    let v = ((u32(a) << 16u) + u32(a)) << 8u;
    let mm6 = punpckldq(mm_from_u32(v));
    let mm5 = punpckldq(mm_from_u32(0x00ff00ffu));
    if (game) {
        let mm4 = punpckldq(mm_from_u32(0x00010001u));
        var mm1 = unpacklbw(mm_from_u32(mm_lo_u32(s)), mm_zero());
        var mm2 = pshufw(mm1, 0xffu);
        mm2 = pmulhuw(mm2, mm6);
        mm1 = psllq8(mm1);
        mm1 = pmulhuw(mm1, paddusw(mm2, mm4));
        mm2 = paddusw(pxor(mm2, mm5), mm4);
        let mm0 = psllq8(unpacklbw(mm_from_u32(mm_lo_u32(d)), mm_zero()));
        let out0 = paddusb(pmulhuw(mm0, mm2), mm1);

        var n1 = unpacklbw(mm_from_u32(mm_hi_u32(s)), mm_zero());
        var n2 = pshufw(n1, 0xffu);
        n2 = pmulhuw(n2, mm6);
        n1 = psllq8(n1);
        n1 = pmulhuw(n1, paddusw(n2, mm4));
        n2 = paddusw(pxor(n2, mm5), mm4);
        let m3 = psllq8(unpacklbw(mm_from_u32(mm_hi_u32(d)), mm_zero()));
        let out1 = paddusb(pmulhuw(m3, n2), n1);
        return packuswb(out0, out1);
    } else {
        var mm1 = unpacklbw(mm_from_u32(mm_lo_u32(s)), mm_zero());
        var mm2 = pshufw(mm1, 0xffu);
        mm2 = pmulhuw(mm2, mm6);
        mm1 = pmulhuw(psllq8(mm1), mm2);
        mm2 = pxor(mm2, mm5);
        let mm0 = psllq8(unpacklbw(mm_from_u32(mm_lo_u32(d)), mm_zero()));
        let out0 = paddusb(pmulhuw(mm0, mm2), mm1);

        var n4 = unpacklbw(mm_from_u32(mm_hi_u32(s)), mm_zero());
        var m1b = pshufw(n4, 0xffu);
        m1b = pmulhuw(m1b, mm6);
        n4 = pmulhuw(psllq8(n4), m1b);
        m1b = pxor(m1b, mm5);
        let m3 = psllq8(unpacklbw(mm_from_u32(mm_hi_u32(d)), mm_zero()));
        let out1 = paddusb(pmulhuw(m3, m1b), n4);
        return packuswb(out0, out1);
    }
}

fn qw_px_ge256_sdk(d: Mm, s: Mm) -> Mm {
    let mm6 = punpckldq(mm_from_u32(0xff00ff00u));
    let raw_s0 = mm_from_u32(mm_lo_u32(s));
    let w0s = pshufw(raw_s0, 0x55u);
    let mm1 = pmulhuw(unpacklbw(raw_s0, mm_zero()), w0s);
    let mm0 = pmulhuw(unpacklbw(mm_from_u32(mm_lo_u32(d)), mm_zero()), pxor(w0s, mm6));
    let raw_s1 = mm_from_u32(mm_hi_u32(s));
    let w1s = pshufw(raw_s1, 0x55u);
    let mm3 = pmulhuw(unpacklbw(raw_s1, mm_zero()), w1s);
    let mm5 = pmulhuw(unpacklbw(mm_from_u32(mm_hi_u32(d)), mm_zero()), pxor(w1s, mm6));
    return packuswb(paddusb(mm0, mm1), paddusb(mm5, mm3));
}

fn qw_px_ge256_game(d: Mm, s: Mm, carry: Carry) -> QwOut {
    let mm5 = punpckldq(mm_from_u32(0x00010001u));
    let mm6 = punpckldq(mm_from_u32(0x01010101u));
    var mm3 = mm_from_pair(carry.mm3);
    let mm1a = unpacklbw(mm_from_u32(mm_lo_u32(s)), mm_zero());
    var mm2a = pshufw(mm1a, 0xffu);
    mm2a = paddusw(mm2a, mm5);
    let s0 = pmulhuw(psllq8(mm1a), mm2a);
    mm3 = unpacklbw(mm3, mm_from_u32(mm_lo_u32(d)));
    mm3 = pmulhuw(mm3, psubusw(mm6, mm2a));
    let o0 = paddusb(s0, mm3);

    let m7 = unpacklbw(mm_from_u32(mm_hi_u32(s)), mm_zero());
    var m2b = pshufw(m7, 0xffu);
    m2b = paddusw(m2b, mm5);
    let s1 = pmulhuw(psllq8(m7), m2b);
    mm3 = unpacklbw(mm3, mm_from_u32(mm_hi_u32(d)));
    mm3 = pmulhuw(mm3, psubusw(mm6, m2b));
    let o1 = paddusb(s1, mm3);
    var out_c = carry;
    out_c.mm3 = mm_as_pair(mm3);
    return QwOut(packuswb(o0, o1), out_c);
}

fn qw_add_lt256(d: Mm, s: Mm, a: i32) -> Mm {
    let mm6 = punpckldq(mm_from_u32((u32(a) << 16u) + u32(a)));
    let mm1 = psrlw8(pmullw(unpacklbw(mm_from_u32(mm_lo_u32(s)), mm_zero()), mm6));
    let mm2 = psrlw8(pmullw(unpacklbw(mm_from_u32(mm_hi_u32(s)), mm_zero()), mm6));
    return paddusb(d, packuswb(mm1, mm2));
}

fn mul_dword(d_w0: u32, s_w0: u32) -> u32 {
    let mm2 = punpckldq(mm_from_u32(0x00010001u));
    var mm1 = unpacklbw(mm_from_u32(s_w0), mm_zero());
    mm1 = paddusw(mm1, mm2);
    var mm0 = unpacklbw(mm_from_u32(d_w0), mm_zero());
    mm0 = psllq8(mm0);
    mm0 = pmulhuw(mm0, mm1);
    return mm_lo_u32(packuswb(mm0, mm2));
}

fn qw_screen_sdk(d: Mm, s: Mm, carry: Carry) -> QwOut {
    let l0 = mm_from_pair(carry.l0);
    let l2 = mm_from_pair(carry.l2);
    var mm0 = unpacklbw(l0, mm_from_u32(mm_lo_u32(d)));
    var mm2 = unpacklbw(l2, mm_from_u32(mm_hi_u32(d)));
    var mm1 = unpacklbw(mm_from_u32(mm_lo_u32(s)), mm_zero());
    var mm3 = unpacklbw(mm_from_u32(mm_hi_u32(s)), mm_zero());
    let mm4 = unpacklbw(mm_from_u32(mm_lo_u32(d)), mm_zero());
    let mm5 = unpacklbw(mm_from_u32(mm_hi_u32(d)), mm_zero());
    mm0 = pmulhuw(mm0, mm1);
    mm2 = pmulhuw(mm2, mm3);
    mm1 = paddusw(psubusw(mm1, mm0), mm4);
    mm3 = paddusw(psubusw(mm3, mm2), mm5);
    var out_c = carry;
    out_c.l0 = mm_as_pair(mm0);
    out_c.l2 = mm_as_pair(mm2);
    return QwOut(packuswb(mm1, mm3), out_c);
}

fn qw_screen_game(d: Mm, s: Mm, carry: Carry) -> QwOut {
    let mm6 = punpckldq(mm_from_u32(0x00010001u));
    var mm0 = mm_from_pair(carry.l0);
    var mm2 = mm_from_pair(carry.l2);
    let mm4 = mm_from_u32(mm_lo_u32(d));
    var mm1 = mm_from_u32(mm_lo_u32(s));
    mm0 = unpacklbw(mm0, mm4);
    mm1 = unpacklbw(mm1, mm_zero());
    mm1 = paddusw(mm1, mm6);
    mm0 = pmulhuw(mm0, mm1);
    let mm4b = unpacklbw(mm4, mm_zero());
    mm2 = unpacklbw(mm2, mm_from_u32(mm_hi_u32(d)));
    var mm3 = mm_from_u32(mm_hi_u32(s));
    mm3 = unpacklbw(mm3, mm_zero());
    mm3 = paddusw(mm3, mm6);
    mm2 = pmulhuw(mm2, mm3);
    let mm5 = unpacklbw(mm_from_u32(mm_hi_u32(d)), mm_zero());
    mm1 = psubusw(mm1, mm0);
    mm3 = psubusw(mm3, mm2);
    mm1 = psubusw(mm1, mm6);
    mm3 = psubusw(mm3, mm6);
    mm1 = paddusw(mm1, mm4b);
    mm3 = paddusw(mm3, mm5);
    var out_c = carry;
    out_c.l0 = mm_as_pair(mm0);
    out_c.l2 = mm_as_pair(mm2);
    return QwOut(packuswb(mm1, mm3), out_c);
}

fn qw_linearburn(d: Mm, s: Mm) -> Mm {
    let mm6 = punpckldq(mm_from_u32(0x00ff00ffu));
    let mm0 = psubusw(paddusw(unpacklbw(mm_from_u32(mm_lo_u32(d)), mm_zero()), unpacklbw(mm_from_u32(mm_lo_u32(s)), mm_zero())), mm6);
    let mm2 = psubusw(paddusw(unpacklbw(mm_from_u32(mm_hi_u32(d)), mm_zero()), unpacklbw(mm_from_u32(mm_hi_u32(s)), mm_zero())), mm6);
    return packuswb(mm0, mm2);
}

fn qw_linearlight(d: Mm, s: Mm) -> Mm {
    let mm6 = Mm(0u, 1u, 0u, 1u, 0u, 1u, 0u, 1u);
    let mm0 = unpacklbw(mm_from_u32(mm_lo_u32(d)), mm_zero());
    let mm1 = unpacklbw(mm_from_u32(mm_lo_u32(s)), mm_zero());
    let mm2 = unpacklbw(mm_from_u32(mm_hi_u32(d)), mm_zero());
    let mm3 = unpacklbw(mm_from_u32(mm_hi_u32(s)), mm_zero());
    let out_lo = psubusw(paddusw(mm0, psllw1(mm1)), mm6);
    let out_hi = psubusw(paddusw(mm2, psllw1(mm3)), mm6);
    return packuswb(out_lo, out_hi);
}

fn mmx_w2_lane_q(m: u32, c16: u32, w0: u32, w1: u32, odd: bool) -> u32 {
    let prod = (m * c16) & 0xffffu;
    let base_w = select(w0, w1, odd);
    let raw = (prod + base_w) & 0xffffu;
    let signed = bitcast<i32>(raw << 16u) >> 16;
    var sat = 0u;
    if (signed < 0) { sat = 0u; } else if (signed > 255) { sat = 255u; } else { sat = u32(signed); }
    return sat + 1u;
}

fn packus_i16_sat(v: u32) -> u32 {
    let s = bitcast<i32>(v << 16u) >> 16;
    return u32(clamp(s, 0, 255));
}

fn k402_lane(s_b: u32, m_b: u32, d_b: u32, m1_b: u32, c16: u32, w0: u32, w1: u32, odd: bool, first_half: bool) -> u32 {
    let c = mmx_w2_lane_q(m_b, c16, w0, w1, odd);
    let s_eff = select(s_b << 8u, m1_b | (s_b << 8u), first_half);
    let v1 = ((s_eff * c) >> 16u) + d_b;
    let v2 = ((d_b << 8u) * c) >> 16u;
    return packus_i16_sat((v1 - v2) & 0xffffu);
}

fn qw_k402f40(d: Mm, s: Mm, m: Mm, carry: Carry, t: i32, ta: i32) -> QwOut {
    let c16 = u32(ta >> 1) & 0xffffu;
    let b32 = (u32(t + t * (ta >> 1) - (ta << 7)) << 16u) + u32(t + t * (ta >> 1) - (ta << 7));
    let w0 = b32 & 0xffffu;
    let w1 = (b32 >> 16u) & 0xffffu;
    let m1 = mm_from_pair(carry.mm1);
    let o0 = k402_lane(s.b0, m.b0, d.b0, m1.b0, c16, w0, w1, false, true);
    let o1 = k402_lane(s.b1, m.b1, d.b1, m1.b1, c16, w0, w1, true, true);
    let o2 = k402_lane(s.b2, m.b2, d.b2, m1.b2, c16, w0, w1, false, true);
    let o3 = k402_lane(s.b3, m.b3, d.b3, m1.b3, c16, w0, w1, true, true);
    let o4 = k402_lane(s.b4, m.b4, d.b4, 0u, c16, w0, w1, false, false);
    let o5 = k402_lane(s.b5, m.b5, d.b5, 0u, c16, w0, w1, true, false);
    let o6 = k402_lane(s.b6, m.b6, d.b6, 0u, c16, w0, w1, false, false);
    let o7 = k402_lane(s.b7, m.b7, d.b7, 0u, c16, w0, w1, true, false);
    let mm1_next = Mm(o0, o1, o2, o3, o4, o5, o6, o7);
    var out_c = carry;
    out_c.mm1 = mm_as_pair(mm1_next);
    return QwOut(mm1_next, out_c);
}

fn mask_lut_w(t: i32, ta: i32, layer_a: i32, m: u32) -> i32 {
    if (ta == 256) {
        let raw = select(256, 0, i32(m) < 256 - t);
        return (raw * layer_a) >> 8;
    }
    let half = ta >> 1;
    let base = (half * t) - (ta << 7) + t;
    let v = min(((i32(m) * ta) >> 1) + base, 255);
    return ((v + 1) * layer_a) >> 8;
}

fn masked_tail_byte(d: u32, s: u32, m_byte: u32, t: i32, ta: i32, layer_a: i32) -> u32 {
    let w = mask_lut_w(t, ta, layer_a, m_byte);
    if (w <= 1) { return d; }
    let di = i32(d);
    let si = i32(s);
    return u32(di - (((di - si) * w) >> 8)) & 0xffu;
}

fn masked_general_px(d: u32, s: u32, m: u32, mode_code: u32, job68: bool, layer_a: i32, t: i32, ta: i32) -> u32 {
    let mode = select(0u, mode_code, mode_code <= 18u);
    let w = mask_lut_w(t, ta, layer_a, px_b0(m));
    if (w <= 1) { return d; }
    let db0 = px_b0(d); let dg0 = px_b1(d); let dr0 = px_b2(d);
    let sb0 = px_b0(s); let sg0 = px_b1(s); let sr0 = px_b2(s);
    if (job68) {
        let sa = i32(px_b3(s));
        let prod = select((sa + 1) * w, sa * w, mode == 0u);
        let b = u32(i32(db0) + ((table_t(mode, i32(db0), i32(sb0)) - i32(db0)) * prod >> 16)) & 0xffu;
        let g = u32(i32(dg0) + ((table_t(mode, i32(dg0), i32(sg0)) - i32(dg0)) * prod >> 16)) & 0xffu;
        let r = u32(i32(dr0) + ((table_t(mode, i32(dr0), i32(sr0)) - i32(dr0)) * prod >> 16)) & 0xffu;
        return pack_px(b, g, r, px_b3(d));
    } else if (mode == 0u) {
        let b = u32(i32(db0) + ((i32(sb0) - i32(db0)) * w >> 8)) & 0xffu;
        let g = u32(i32(dg0) + ((i32(sg0) - i32(dg0)) * w >> 8)) & 0xffu;
        let r = u32(i32(dr0) + ((i32(sr0) - i32(dr0)) * w >> 8)) & 0xffu;
        return pack_px(b, g, r, px_b3(d));
    } else {
        let b = u32(i32(db0) + ((table_t(mode, i32(db0), i32(sb0)) - i32(db0)) * w >> 8)) & 0xffu;
        let g = u32(i32(dg0) + ((table_t(mode, i32(dg0), i32(sg0)) - i32(dg0)) * w >> 8)) & 0xffu;
        let r = u32(i32(dr0) + ((table_t(mode, i32(dr0), i32(sr0)) - i32(dr0)) * w >> 8)) & 0xffu;
        return pack_px(b, g, r, px_b3(d));
    }
}

fn k4030_px_bgra(d: u32, s: u32, m: u32, t: i32, ta: i32, layer_a: i32) -> u32 {
    let w = mask_lut_w(t, ta, layer_a, px_b0(m));
    if (w <= 1) { return d; }
    let db = i32(px_b0(d)); let dg = i32(px_b1(d)); let dr = i32(px_b2(d));
    let sb = i32(px_b0(s)); let sg = i32(px_b1(s)); let sr = i32(px_b2(s));
    let b = u32(db - (((db - sb) * w) >> 8)) & 0xffu;
    let g = u32(dg - (((dg - sg) * w) >> 8)) & 0xffu;
    let r = u32(dr - (((dr - sr) * w) >> 8)) & 0xffu;
    return pack_px(b, g, r, px_b3(d));
}


fn blend_diff_px(d: u32, s: u32, a: i32) -> u32 {
    let db = i32(px_b0(d)); let dg = i32(px_b1(d)); let dr = i32(px_b2(d));
    let sb = i32(px_b0(s)); let sg = i32(px_b1(s)); let sr = i32(px_b2(s));
    let b = u32(db + ((table_t(8u, db, sb) - db) * a) / 256) & 0xffu;
    let g = u32(dg + ((table_t(8u, dg, sg) - dg) * a) / 256) & 0xffu;
    let r = u32(dr + ((table_t(8u, dr, sr) - dr) * a) / 256) & 0xffu;
    return pack_px(b, g, r, px_b3(d));
}
