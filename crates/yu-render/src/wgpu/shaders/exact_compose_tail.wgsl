fn unmasked_pro_len(dst_byte_offset: u32, bc: u32, mode_code: u32, pixel_alpha: bool, layer_a: i32) -> u32 {
    let full = layer_a >= 256;
    if (!pixel_alpha) {
        if (mode_code == 0u && !full) { return min(bc, (8u - (dst_byte_offset & 7u)) & 7u); }
        if (mode_code == 1u && full) { return min(bc, (8u - (dst_byte_offset & 7u)) & 7u); }
        return 0u;
    }
    if (mode_code == 0u) { return min(bc, dst_byte_offset & 4u); }
    return 0u;
}

struct LoadedQw {
    d: Mm,
    s: Mm,
    m: Mm,
}

fn bgra_from_tex(v: vec4<f32>) -> u32 {
    return u32(round(v.b * 255.0)) | (u32(round(v.g * 255.0)) << 8u) | (u32(round(v.r * 255.0)) << 16u) | (u32(round(v.a * 255.0)) << 24u);
}

fn bgra_from_rgba4(c: array<u32, 4>) -> u32 {
    return (c[2] & 0xffu) | ((c[1] & 0xffu) << 8u) | ((c[0] & 0xffu) << 16u) | ((c[3] & 0xffu) << 24u);
}

fn bgra_to_mm_pair(c0: u32, c1: u32) -> Mm {
    return Mm(
        c0 & 0xffu, (c0 >> 8u) & 0xffu, (c0 >> 16u) & 0xffu, (c0 >> 24u) & 0xffu,
        c1 & 0xffu, (c1 >> 8u) & 0xffu, (c1 >> 16u) & 0xffu, (c1 >> 24u) & 0xffu,
    );
}

fn mm_lo_px(m: Mm) -> u32 {
    return (m.b0 & 0xffu) | ((m.b1 & 0xffu) << 8u) | ((m.b2 & 0xffu) << 16u) | ((m.b3 & 0xffu) << 24u);
}

fn mm_hi_px(m: Mm) -> u32 {
    return (m.b4 & 0xffu) | ((m.b5 & 0xffu) << 8u) | ((m.b6 & 0xffu) << 16u) | ((m.b7 & 0xffu) << 24u);
}

fn sample_s_bgra(px: i32, py: i32) -> u32 {
    let dx = select(f32(px) + 0.5 - u.left, u.left - (f32(px) + 0.5), (u.flags & 4u) != 0u);
    let dy = select(f32(py) + 0.5 - u.top, u.top - (f32(py) + 0.5), (u.flags & 8u) != 0u);
    return bgra_from_rgba4(sample_src_exact(dx, dy, (u.flags & 512u) != 0u));
}

fn sample_m_bgra(px: i32, py: i32) -> u32 {
    if (u.mask_tex_w == 0u || u.mask_tex_h == 0u) {
        return 255u << 24u;
    }
    let dx = select(f32(px) + 0.5 - u.left, u.left - (f32(px) + 0.5), (u.flags & 4u) != 0u);
    let dy = select(f32(py) + 0.5 - u.top, u.top - (f32(py) + 0.5), (u.flags & 8u) != 0u);
    let m = sample_mask_exact(dx, dy, (u.flags & 512u) != 0u);
    return bgra_from_rgba4(m);
}

fn load_qw(py: i32, byte_pos: u32, masked: bool) -> LoadedQw {
    let px0 = u.clip_x0 + i32(byte_pos / 4u);
    let px1 = px0 + 1;
    let d0 = bgra_from_tex(textureLoad(dst_tex, vec2<i32>(px0, py), 0));
    let d1 = bgra_from_tex(textureLoad(dst_tex, vec2<i32>(px1, py), 0));
    let s0 = sample_s_bgra(px0, py);
    let s1 = sample_s_bgra(px1, py);
    var m0 = 255u << 24u;
    var m1 = 255u << 24u;
    if (masked) {
        m0 = sample_m_bgra(px0, py);
        m1 = sample_m_bgra(px1, py);
    }
    return LoadedQw(bgra_to_mm_pair(d0, d1), bgra_to_mm_pair(s0, s1), bgra_to_mm_pair(m0, m1));
}



fn qw_body_step(d: Mm, s: Mm, m: Mm, st: Carry, mode_code: u32, masked: bool, pixel_alpha: bool, layer_a: i32, full: bool, game: bool, t: i32, ta: i32) -> QwOut {
    var out_c = st;
    let mode = select(0u, mode_code, mode_code <= 18u);
    if (masked) {
        let slot = bitcast<i32>(u32(layer_a & 0xffff) << 16u) >> 24;
        if (!pixel_alpha && mode == 0u && slot == 1) {
            if (ta == 256) {
                let p0 = k4030_px_bgra(mm_lo_px(d), mm_lo_px(s), mm_lo_px(m), t, ta, layer_a);
                let p1 = k4030_px_bgra(mm_hi_px(d), mm_hi_px(s), mm_hi_px(m), t, ta, layer_a);
                return QwOut(bgra_to_mm_pair(p0, p1), out_c);
            }
            return qw_k402f40(d, s, m, st, t, ta);
        }
        let p0 = masked_general_px(mm_lo_px(d), mm_lo_px(s), mm_lo_px(m), mode_code, pixel_alpha, layer_a, t, ta);
        let p1 = masked_general_px(mm_hi_px(d), mm_hi_px(s), mm_hi_px(m), mode_code, pixel_alpha, layer_a, t, ta);
        return QwOut(bgra_to_mm_pair(p0, p1), out_c);
    }
    if (!pixel_alpha) {
        if (mode == 0u) {
            if (full) { return QwOut(s, out_c); }
            return QwOut(qw_normal_op_lt256(d, s, layer_a), out_c);
        }
        if (mode == 1u) {
            if (full) { return QwOut(paddusb(d, s), out_c); }
            return QwOut(qw_add_lt256(d, s, layer_a), out_c);
        }
        if (mode == 2u) {
            if (full) { return QwOut(psubusb(s, d), out_c); }
            let p0 = blend_px(mm_lo_px(d), mm_lo_px(s), layer_a, 2u);
            let p1 = blend_px(mm_hi_px(d), mm_hi_px(s), layer_a, 2u);
            return QwOut(bgra_to_mm_pair(p0, p1), out_c);
        }
        if (mode == 3u && full) {
            let p0 = mul_dword(mm_lo_u32(d), mm_lo_u32(s));
            let p1 = mul_dword(mm_hi_u32(d), mm_hi_u32(s));
            return QwOut(bgra_to_mm_pair(p0, p1), out_c);
        }
        if (mode == 5u && full) {
            if (game) { return qw_screen_game(d, s, st); }
            return qw_screen_sdk(d, s, st);
        }
        if (mode == 6u && full) {
            return QwOut(Mm(max(d.b0,s.b0), max(d.b1,s.b1), max(d.b2,s.b2), max(d.b3,s.b3), max(d.b4,s.b4), max(d.b5,s.b5), max(d.b6,s.b6), max(d.b7,s.b7)), out_c);
        }
        if (mode == 7u && full) {
            return QwOut(Mm(min(d.b0,s.b0), min(d.b1,s.b1), min(d.b2,s.b2), min(d.b3,s.b3), min(d.b4,s.b4), min(d.b5,s.b5), min(d.b6,s.b6), min(d.b7,s.b7)), out_c);
        }
        if (mode == 8u && !full) {
            let d_lo = mm_lo_px(d); let s_lo = mm_lo_px(s);
            let d_hi = mm_hi_px(d); let s_hi = mm_hi_px(s);
            let p0 = blend_diff_px(d_lo, s_lo, layer_a);
            let p1 = blend_diff_px(d_hi, s_hi, layer_a);
            return QwOut(bgra_to_mm_pair(p0, p1), out_c);
        }
        if (mode == 13u && full) { return QwOut(qw_linearburn(d, s), out_c); }
        if (mode == 17u && full) { return QwOut(qw_linearlight(d, s), out_c); }
        let eff = select(layer_a, 256, full);
        let p0 = blend_px(mm_lo_px(d), mm_lo_px(s), eff, mode);
        let p1 = blend_px(mm_hi_px(d), mm_hi_px(s), eff, mode);
        return QwOut(bgra_to_mm_pair(p0, p1), out_c);
    }
    if (mode == 0u) {
        if (full) {
            if (game) { return qw_px_ge256_game(d, s, st); }
            return QwOut(qw_px_ge256_sdk(d, s), out_c);
        }
        return QwOut(qw_px_lt256(d, s, layer_a, game), out_c);
    }
    let sa0 = i32(px_b3(mm_lo_px(s)));
    let sa1 = i32(px_b3(mm_hi_px(s)));
    let eff0 = select((sa0 * layer_a + layer_a) >> 8, sa0 + 1, full);
    let eff1 = select((sa1 * layer_a + layer_a) >> 8, sa1 + 1, full);
    let p0 = blend_px(mm_lo_px(d), mm_lo_px(s), eff0, mode);
    let p1 = blend_px(mm_hi_px(d), mm_hi_px(s), eff1, mode);
    return QwOut(bgra_to_mm_pair(p0, p1), out_c);
}

// Byte-exact scalar step for prologue / tail bytes (non-masked, and masked carry branch).
// `m_byte` is the mask byte at this exact byte position.
fn scalar_byte_step(d: u32, s: u32, s_alpha: u32, m_byte: u32, mode_code: u32, masked: bool, pixel_alpha: bool, layer_a: i32, full: bool, t: i32, ta: i32) -> u32 {
    let mode = select(0u, mode_code, mode_code <= 18u);
    if (masked) {
        let slot = bitcast<i32>(u32(layer_a & 0xffff) << 16u) >> 24;
        if (!pixel_alpha && mode == 0u && slot == 1) {
            let w = mask_lut_w(t, ta, layer_a, m_byte);
            if (w <= 1) { return d; }
            let di = i32(d); let si = i32(s);
            return u32(di - (((di - si) * w) >> 8)) & 0xffu;
        }
        return d;
    }
    if (!pixel_alpha) {
        if (mode == 0u && !full) { return lerp_byte(d, s, layer_a); }
        if (mode == 1u && full) { return blend_scalar_t_byte(d, s, 256, 1u); }
        if (mode == 1u && !full) { return blend_scalar_t_byte(d, s, layer_a, 1u); }
        if (mode == 2u) {
            if (full) { return u32(table_t(2u, i32(d), i32(s))); }
            return blend_scalar_t_byte(d, s, layer_a, 2u);
        }
        if (mode == 3u && full) { return u32(table_t(3u, i32(d), i32(s))); }
        if (mode == 5u && full) { return u32(table_t(5u, i32(d), i32(s))); }
        if (mode == 6u && full) { return u32(table_t(6u, i32(d), i32(s))); }
        if (mode == 7u && full) { return u32(table_t(7u, i32(d), i32(s))); }
        if (mode == 8u && !full) {
            let t0 = table_t(8u, i32(d), i32(s)) - i32(d);
            return u32(i32(d) + (t0 * layer_a) / 256) & 0xffu;
        }
        if (mode == 13u && full) { return u32(table_t(13u, i32(d), i32(s))); }
        if (mode == 17u && full) { return u32(table_t(17u, i32(d), i32(s))); }
        return blend_scalar_t_byte(d, s, select(layer_a, 256, full), mode);
    }
    if (mode == 0u) {
        let s_eff = select((((i32(s_alpha) * layer_a) >> 8) & 0xff) + 1, i32(s_alpha) + 1, full);
        return lerp_byte(d, s, s_eff);
    }
    let sa = i32(s_alpha);
    let eff = select((sa * layer_a + layer_a) >> 8, sa + 1, full);
    return blend_scalar_t_byte(d, s, eff, mode);
}

fn store_out_bgra(py: i32, px: i32, c: u32) {
    let b = f32(c & 0xffu) / 255.0;
    let g = f32((c >> 8u) & 0xffu) / 255.0;
    let r = f32((c >> 16u) & 0xffu) / 255.0;
    let a = f32((c >> 24u) & 0xffu) / 255.0;
    textureStore(out_tex, vec2<i32>(px, py), vec4<f32>(r, g, b, a));
}

@compute @workgroup_size(64)
fn exact_compose_main(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) tid: u32) {
    let bc = u.clip_w * 4u;
    let masked = (u.flags & 2u) != 0u;
    let pixel_alpha = (u.flags & 1u) != 0u;
    let mode_code = u.mode_code;
    let layer_a = u.layer_a;
    let t = u.t;
    let ta = u.ta;
    let full = layer_a >= 256;
    let game = true;
    let mode = select(0u, mode_code, mode_code <= 18u);
    let ry = wid.y;
    let py = u.clip_y0 + i32(ry);
    if (py < 0 || py >= i32(u.dst_h)) { return; }
    let row_byte_off = u32((i32(py) * i32(u.dst_w) + u.clip_x0)) * 4u;

    var pro: u32 = 0u;
    if (!masked) {
        pro = unmasked_pro_len(row_byte_off, bc, mode_code, pixel_alpha, layer_a);
    }
    let body_end = pro + (((bc - pro) >> 3u) << 3u);
    let qwords = (body_end - pro) >> 3u;

    let seg_q = 4u;
    let warm_q = 4u;
    let nseg = max(1u, (qwords + seg_q - 1u) / seg_q);
    let s = wid.x * 64u + tid;

    let slot = bitcast<i32>(u32(layer_a & 0xffff) << 16u) >> 24;
    let masked_carry = masked && !pixel_alpha && mode == 0u && slot == 1;
    let tail_byte_exact = masked_carry;

    if (s == 0u) {
        // Prologue bytes [0, pro)
        if (pro > 0u) {
            for (var b = 0u; b < pro; b += 4u) {
                let px = u.clip_x0 + i32(b / 4u);
                let d_c = bgra_from_tex(textureLoad(dst_tex, vec2<i32>(px, py), 0));
                let s_c = sample_s_bgra(px, py);
                var out_c = d_c;
                for (var k = 0u; k < 4u && b + k < pro; k++) {
                    let sh = k * 8u;
                    let db = (d_c >> sh) & 0xffu;
                    let sb = (s_c >> sh) & 0xffu;
                    let mb = (sample_m_bgra(px, py) >> sh) & 0xffu;
                    let ob = scalar_byte_step(db, sb, (s_c >> 24u) & 0xffu, mb, mode_code, masked, pixel_alpha, layer_a, full, t, ta);
                    out_c = (out_c & ~(0xffu << sh)) | (ob << sh);
                }
                store_out_bgra(py, px, out_c);
            }
        }
        // Tail bytes [body_end, bc)
        if (body_end < bc) {
            let px = u.clip_x0 + i32(body_end / 4u);
            let d_c = bgra_from_tex(textureLoad(dst_tex, vec2<i32>(px, py), 0));
            let s_c = sample_s_bgra(px, py);
            if (!masked && pixel_alpha && mode == 0u) {
                let sa = i32((s_c >> 24u) & 0xffu);
                let eff = select((((sa * layer_a) >> 8) & 0xff) + 1, sa + 1, full);
                store_out_bgra(py, px, lerp_px(d_c, s_c, eff));
            } else if (masked && !masked_carry) {
                let m_c = sample_m_bgra(px, py);
                store_out_bgra(py, px, masked_general_px(d_c, s_c, m_c, mode_code, pixel_alpha, layer_a, t, ta));
            } else {
                let m_c = sample_m_bgra(px, py);
                var out_c = d_c;
                for (var k = 0u; k < 4u && body_end + k < bc; k++) {
                    let sh = k * 8u;
                    let db = (d_c >> sh) & 0xffu;
                    let sb = (s_c >> sh) & 0xffu;
                    let mb = (m_c >> sh) & 0xffu;
                    let ob = scalar_byte_step(db, sb, (s_c >> 24u) & 0xffu, mb, mode_code, masked, pixel_alpha, layer_a, full, t, ta);
                    out_c = (out_c & ~(0xffu << sh)) | (ob << sh);
                }
                store_out_bgra(py, px, out_c);
            }
        }
    }

    if (s >= nseg) { return; }

    let seg_a = pro + s * seg_q * 8u;
    let seg_b = min(body_end, seg_a + seg_q * 8u);
    let warm_a = select(max(pro, seg_a - warm_q * 8u), pro, s == 0u);

    var st = Carry(vec2<u32>(0u, 0u), vec2<u32>(0u, 0u), vec2<u32>(0u, 0u), vec2<u32>(0u, 0u));
    if (s == 0u && ry > 0u && (masked_carry || (!masked && pixel_alpha && mode == 0u && full && game))) {
        let prev_py = py - 1;
        let prev_row_byte_off = u32((i32(prev_py) * i32(u.dst_w) + u.clip_x0)) * 4u;
        let prev_pro = select(unmasked_pro_len(prev_row_byte_off, bc, mode_code, pixel_alpha, layer_a), 0u, masked);
        let prev_body_end = prev_pro + (((bc - prev_pro) >> 3u) << 3u);
        if (prev_body_end >= prev_pro + 32u) {
            var pq = prev_body_end - 32u;
            loop {
                if (pq >= prev_body_end) { break; }
                let lp = load_qw(prev_py, pq, masked);
                st = qw_body_step(lp.d, lp.s, lp.m, st, mode_code, masked, pixel_alpha, layer_a, full, game, t, ta).carry;
                pq += 8u;
            }
        } else {
            for (var pr = 0u; pr < ry; pr++) {
                let ppy = u.clip_y0 + i32(pr);
                let prbo = u32((i32(ppy) * i32(u.dst_w) + u.clip_x0)) * 4u;
                let ppro = select(unmasked_pro_len(prbo, bc, mode_code, pixel_alpha, layer_a), 0u, masked);
                let pbe = ppro + (((bc - ppro) >> 3u) << 3u);
                var pq = ppro;
                loop {
                    if (pq >= pbe) { break; }
                    let lp = load_qw(ppy, pq, masked);
                    st = qw_body_step(lp.d, lp.s, lp.m, st, mode_code, masked, pixel_alpha, layer_a, full, game, t, ta).carry;
                    pq += 8u;
                }
            }
        }
    }
    var wq = warm_a;
    loop {
        if (wq >= seg_a) { break; }
        let lw = load_qw(py, wq, masked);
        st = qw_body_step(lw.d, lw.s, lw.m, st, mode_code, masked, pixel_alpha, layer_a, full, game, t, ta).carry;
        wq += 8u;
    }

    var q = seg_a;
    loop {
        if (q >= seg_b) { break; }
        let lq = load_qw(py, q, masked);
        let res = qw_body_step(lq.d, lq.s, lq.m, st, mode_code, masked, pixel_alpha, layer_a, full, game, t, ta);
        st = res.carry;
        let px0 = u.clip_x0 + i32(q / 4u);
        let px1 = px0 + 1;
        if (q >= pro) {
            store_out_bgra(py, px0, mm_lo_px(res.val));
            store_out_bgra(py, px1, mm_hi_px(res.val));
        }
        q += 8u;
    }
}
