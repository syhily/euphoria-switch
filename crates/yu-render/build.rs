use std::env;
use std::fs;
use std::path::Path;

fn extract_fn(src: &str, sig_prefix: &str) -> String {
    let start = src.find(sig_prefix).unwrap_or_else(|| panic!("missing {sig_prefix}"));
    let open = src[start..].find('{').unwrap() + start;
    let mut depth = 0usize;
    for (off, ch) in src[open..].char_indices() {
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return src[start..open + off + 1].to_string();
            }
        }
    }
    panic!("unclosed {sig_prefix}");
}

fn main() {
    let dir = "src/wgpu/shaders";
    for f in [
        "engine_row_lib.wgsl",
        "exact_io.wgsl",
        "exact_sample_body.wgsl",
        "exact_prep.wgsl",
        "exact_main.wgsl",
    ] {
        println!("cargo:rerun-if-changed={dir}/{f}");
    }

    let out_dir = env::var("OUT_DIR").unwrap();
    let out = Path::new(&out_dir);

    let lib = fs::read_to_string(format!("{dir}/engine_row_lib.wgsl")).unwrap();
    let io_b = fs::read_to_string(format!("{dir}/exact_io.wgsl")).unwrap();
    let sample_body = fs::read_to_string(format!("{dir}/exact_sample_body.wgsl")).unwrap();
    let prep_entry = fs::read_to_string(format!("{dir}/exact_prep.wgsl")).unwrap();
    let main_entry = fs::read_to_string(format!("{dir}/exact_main.wgsl")).unwrap();

    fs::write(out.join("exact_sample.wgsl"), sample_body).unwrap();

    let mut kernel_only = String::from(
        "struct Mm { b: array<u32, 8>, };\nstruct U64Pair { lo: u32, hi: u32, };\nvar<private> row_base: u32;\nvar<private> row_len: u32;\nvar<private> row_mm1: U64Pair;\nvar<private> row_mm3: U64Pair;\nvar<private> row_lut: array<i32, 256>;\n\
         fn d_get(i: u32) -> u32 { return buf_dst[row_base + i]; }\n\
         fn d_set(i: u32, v: u32) { buf_dst[row_base + i] = v; }\n\
         fn s_get(i: u32) -> u32 { return buf_src[row_base + i]; }\n\
         fn m_get(i: u32) -> u32 { return buf_mask[row_base + i]; }\n",
    );
    for fn_name in [
        "mm_zero",
        "mm_from_u32",
        "mm_from_pair",
        "mm_as_pair",
        "mm_splat_word",
        "dst_slice8",
        "src_slice8",
        "dst_u32",
        "src_u32",
        "store_dst_mm",
        "unpacklbw",
        "punpckldq",
        "pshufw",
        "pmulhuw",
        "pmullw",
        "pmulhw",
        "psrlw",
        "psllw_words",
        "psllq",
        "psubw",
        "paddw",
        "paddusw",
        "psubusw",
        "paddusb",
        "psubusb",
        "pavgb",
        "pxor",
        "packus_one",
        "packuswb",
        "table_t",
        "blend_scalar_t_byte",
        "lerp_byte",
        "k_normal_op_a_lt256",
        "k_normal_px_a_lt256",
        "k_normal_px_a_ge256_sdk",
        "k_normal_px_a_ge256_game",
        "k_copy_row",
        "k_add_401124",
        "k_add_4011e4",
        "k_sub_414cc4",
        "k_sub_4029d0",
        "k_mul_4026a0",
        "k_px_scalar_table_row",
        "k_op_scalar_table_row",
        "k_diff_415acc",
        "k_linearburn_401b4c",
        "k_linearlight_401ccc",
        "mmx_screen_4028c4_loop",
        "screen_full_840",
        "k_minmax_full_row",
        "mask_transition_lut_entry",
        "bcast_pair_words",
        "mmx_w2_lane",
        "k_4030e4_row",
        "mm_new_from_arr",
        "k_402f40_row",
    ] {
        kernel_only.push('\n');
        kernel_only.push_str(&extract_fn(&lib, &format!("fn {fn_name}(")));
        kernel_only.push('\n');
    }
    kernel_only.push_str("fn engine_table_lookup(mode: u32, d: u32, s: u32) -> u32 {\n    if (mode == 0u) { return s; }\n    if (mode == 1u) { return min(d + s, 255u); }\n    if (mode == 2u) { return select(s - d, 0u, s < d); }\n    if (mode >= 3u && mode <= 18u) {\n        let idx = s * 256u + d;\n        let coord = vec2<i32>(i32(idx & 255u), i32(idx >> 8u));\n        if (mode <= 6u) { return textureLoad(tbl0, coord, 0)[mode - 3u]; }\n        if (mode <= 10u) { return textureLoad(tbl1, coord, 0)[mode - 7u]; }\n        if (mode <= 14u) { return textureLoad(tbl2, coord, 0)[mode - 11u]; }\n        return textureLoad(tbl3, coord, 0)[mode - 15u];\n    }\n    return s;\n}\n");

    for mode in 0..19u32 {
        let unmasked_call = match mode {
            0 => "if (job67) { if (layer_a >= 256) { if (game) { k_normal_px_a_ge256_game(dst_byte_offset); } else { k_normal_px_a_ge256_sdk(dst_byte_offset); } } else { k_normal_px_a_lt256(layer_a, dst_byte_offset, game); } } else { if (layer_a >= 256) { k_copy_row(); } else { k_normal_op_a_lt256(layer_a, dst_byte_offset); } }".to_string(),
            1 => "if (job67) { k_px_scalar_table_row(layer_a, 1u, layer_a >= 256); } else if (layer_a >= 256) { k_add_4011e4(dst_byte_offset); } else { k_add_401124(layer_a); }".to_string(),
            2 => "if (job67) { k_px_scalar_table_row(layer_a, 2u, layer_a >= 256); } else if (layer_a >= 256) { k_sub_4029d0(); } else { k_sub_414cc4(layer_a); }".to_string(),
            3 => "if (job67) { k_px_scalar_table_row(layer_a, 3u, layer_a >= 256); } else if (layer_a >= 256) { k_mul_4026a0(); } else { k_op_scalar_table_row(layer_a, 3u, false); }".to_string(),
            4 => "if (job67) { k_px_scalar_table_row(layer_a, 4u, layer_a >= 256); } else { k_op_scalar_table_row(layer_a, 4u, layer_a >= 256); }".to_string(),
            5 => "if (job67) { k_px_scalar_table_row(layer_a, 5u, layer_a >= 256); } else if (layer_a >= 256) { screen_full_840(game); } else { k_op_scalar_table_row(layer_a, 5u, false); }".to_string(),
            6 => "if (job67) { k_px_scalar_table_row(layer_a, 6u, layer_a >= 256); } else if (layer_a >= 256) { k_minmax_full_row(true); } else { k_op_scalar_table_row(layer_a, 6u, false); }".to_string(),
            7 => "if (job67) { k_px_scalar_table_row(layer_a, 7u, layer_a >= 256); } else if (layer_a >= 256) { k_minmax_full_row(false); } else { k_op_scalar_table_row(layer_a, 7u, false); }".to_string(),
            8 => "if (job67) { k_px_scalar_table_row(layer_a, 8u, layer_a >= 256); } else if (layer_a < 256) { k_diff_415acc(layer_a); } else { k_op_scalar_table_row(layer_a, 8u, true); }".to_string(),
            13 => "if (job67) { k_px_scalar_table_row(layer_a, 13u, layer_a >= 256); } else if (layer_a >= 256) { k_linearburn_401b4c(); } else { k_op_scalar_table_row(layer_a, 13u, false); }".to_string(),
            17 => "if (job67) { k_px_scalar_table_row(layer_a, 17u, layer_a >= 256); } else if (layer_a >= 256) { k_linearlight_401ccc(); } else { k_op_scalar_table_row(layer_a, 17u, false); }".to_string(),
            m => format!("if (job67) {{ k_px_scalar_table_row(layer_a, {m}u, layer_a >= 256); }} else {{ k_op_scalar_table_row(layer_a, {m}u, layer_a >= 256); }}"),
        };
        let is_zero = mode == 0;
        let masked_fn = format!(
            "fn exact_masked_row(job68: bool, layer_a: i32, t: i32, ta: i32, bc: u32, mm1_in: U64Pair) -> U64Pair {{\n\
             row_len = bc; row_mm1 = mm1_in; row_mm3 = U64Pair(0u, 0u);\n\
             for (var i = 0u; i < 256u; i++) {{ row_lut[i] = mask_transition_lut_entry(t, ta, layer_a, i32(i)); }}\n\
             let slot = bitcast<i32>(u32(layer_a & 0xffff) << 16u) >> 24;\n\
             if (!job68 && {is_zero} && slot == 1) {{ k_402f40_row(t, ta); return row_mm1; }}\n\
             for (var px = 0u; px < bc / 4u; px++) {{\n\
                 let off = px * 4u;\n\
                 let w = row_lut[m_get(off)];\n\
                 if (w <= 1) {{ continue; }}\n\
                 if (job68) {{\n\
                     let sa = i32(s_get(off + 3u));\n\
                     let prod = select((sa + 1) * w, sa * w, {is_zero});\n\
                     for (var c = 0u; c < 3u; c++) {{\n\
                         let d = i32(d_get(off + c)); let sv = i32(s_get(off + c));\n\
                         let tt = table_t({mode}u, d, sv);\n\
                         d_set(off + c, u32(d + ((tt - d) * prod >> 16)) & 0xffu);\n\
                     }}\n\
                 }} else if ({is_zero}) {{\n\
                     for (var c = 0u; c < 3u; c++) {{\n\
                         let d = i32(d_get(off + c)); let sv = i32(s_get(off + c));\n\
                         d_set(off + c, u32(d + ((sv - d) * w >> 8)) & 0xffu);\n\
                     }}\n\
                 }} else {{\n\
                     for (var c = 0u; c < 3u; c++) {{\n\
                         let d = i32(d_get(off + c)); let sv = i32(s_get(off + c));\n\
                         let tt = table_t({mode}u, d, sv);\n\
                         d_set(off + c, u32(d + ((tt - d) * w >> 8)) & 0xffu);\n\
                     }}\n\
                 }}\n\
             }}\n\
             return row_mm1;\n\
             }}\n"
        );
        let unmasked_fn = format!(
            "fn exact_unmasked_row(job67: bool, layer_a: i32, dst_byte_offset: u32, bc: u32, game: bool, mm3_in: U64Pair) -> U64Pair {{\n\
             row_len = bc; row_mm1 = U64Pair(0u, 0u); row_mm3 = mm3_in;\n\
             {unmasked_call}\n\
             return row_mm3;\n\
             }}\n"
        );

        let prelude = format!("{io_b}\n{kernel_only}\n{unmasked_fn}\n{masked_fn}\n");
        fs::write(
            out.join(format!("exact_prep_{mode}.wgsl")),
            format!("{prelude}{prep_entry}\n"),
        )
        .unwrap();
        fs::write(
            out.join(format!("exact_main_{mode}.wgsl")),
            format!("{prelude}{main_entry}\n"),
        )
        .unwrap();
    }
}
