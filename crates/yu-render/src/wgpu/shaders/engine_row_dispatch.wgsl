fn engine_unmasked_row(mode_code: u32, job67: bool, layer_a: i32, dst_byte_offset: u32, bc: u32, game: bool, mm3_in: U64Pair) -> U64Pair {
    row_len = bc;
    row_mm1 = U64Pair(0u, 0u);
    row_mm3 = mm3_in;
    let mode = select(0u, mode_code, mode_code <= 18u);
    let full = layer_a >= 256;
    if (!job67) {
        if (mode == 0u) {
            if (full) { k_copy_row(); } else { k_normal_op_a_lt256(layer_a, dst_byte_offset); }
        } else if (mode == 1u) {
            if (full) { k_add_4011e4(dst_byte_offset); } else { k_add_401124(layer_a); }
        } else if (mode == 2u) {
            if (full) { k_sub_4029d0(); } else { k_sub_414cc4(layer_a); }
        } else if (mode == 3u) {
            if (full) { k_mul_4026a0(); } else { k_op_scalar_table_row(layer_a, 3u, false); }
        } else if (mode == 5u) {
            if (full) { screen_full_840(game); } else { k_op_scalar_table_row(layer_a, 5u, false); }
        } else if (mode == 6u && full) {
            k_minmax_full_row(true);
        } else if (mode == 7u && full) {
            k_minmax_full_row(false);
        } else if (mode == 8u && !full) {
            k_diff_415acc(layer_a);
        } else if (mode == 13u && full) {
            k_linearburn_401b4c();
        } else if (mode == 17u && full) {
            k_linearlight_401ccc();
        } else {
            k_op_scalar_table_row(layer_a, mode, full);
        }
    } else {
        if (mode == 0u) {
            if (full) {
                if (game) { k_normal_px_a_ge256_game(dst_byte_offset); } else { k_normal_px_a_ge256_sdk(dst_byte_offset); }
            } else {
                k_normal_px_a_lt256(layer_a, dst_byte_offset, game);
            }
        } else {
            k_px_scalar_table_row(layer_a, mode, full);
        }
    }
    return row_mm3;
}

fn engine_masked_row(mode_code: u32, job68: bool, layer_a: i32, t: i32, ta: i32, bc: u32, mm1_in: U64Pair) -> U64Pair {
    row_len = bc;
    row_mm1 = mm1_in;
    row_mm3 = U64Pair(0u, 0u);
    for (var i = 0u; i < 256u; i++) {
        row_lut[i] = mask_transition_lut_entry(t, ta, layer_a, i32(i));
    }
    let mode = select(0u, mode_code, mode_code <= 18u);
    let slot = bitcast<i32>(u32(layer_a & 0xffff) << 16u) >> 24;
    if (!job68 && mode == 0u && slot == 1) {
        k_402f40_row(t, ta);
        return row_mm1;
    }
    for (var px = 0u; px < bc / 4u; px++) {
        let off = px * 4u;
        let w = row_lut[m_get(off)];
        if (w <= 1) { continue; }
        if (job68) {
            let sa = i32(s_get(off + 3u));
            let prod = select((sa + 1) * w, sa * w, mode == 0u);
            for (var c = 0u; c < 3u; c++) {
                let d = i32(d_get(off + c));
                let sv = i32(s_get(off + c));
                let tt = table_t(mode, d, sv);
                d_set(off + c, u32(d + ((tt - d) * prod >> 16)) & 0xffu);
            }
        } else if (mode == 0u) {
            for (var c = 0u; c < 3u; c++) {
                let d = i32(d_get(off + c));
                let sv = i32(s_get(off + c));
                d_set(off + c, u32(d + ((sv - d) * w >> 8)) & 0xffu);
            }
        } else {
            for (var c = 0u; c < 3u; c++) {
                let d = i32(d_get(off + c));
                let sv = i32(s_get(off + c));
                let tt = table_t(mode, d, sv);
                d_set(off + c, u32(d + ((tt - d) * w >> 8)) & 0xffu);
            }
        }
    }
    return row_mm1;
}
