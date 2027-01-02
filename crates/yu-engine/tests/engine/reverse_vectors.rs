use std::collections::BTreeMap;

use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::Viewport;
use yu_gfx::surface::Texture as RenderTexture;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::core::TextureStore;
use yu_test_support::evidence;
use yu_test_support::evidence::get;
use yu_test_support::evidence::int;
use yu_test_support::evidence::ints;
use yu_test_support::evidence::nested_u8;
use yu_test_support::repo_str;
use yu_test_support::soft::SoftRenderer;
use yu_vfs::MemSource;

fn arg(table: &yu_gfx::ParamTable, cmd: &str, name: &str, value: Value) -> yu_model::event::ArgValue {
    let slot = table
        .names_for(cmd)
        .and_then(|names| names.iter().position(|n| n.as_deref() == Some(name)))
        .expect("parameter slot exists") as u8;
    yu_model::event::ArgValue::new(slot, value)
}

fn call(frame: u64, name: &str, args: Vec<yu_model::event::ArgValue>) -> VmEvent {
    VmEvent::DomainCall {
        frame,
        domain: yu_model::event::Domain::Graphics,
        name: name.to_string(),
        args,
        script: None,
        pc: None,
    }
}

fn screen_copy_table() -> yu_gfx::ParamTable {
    let fmt = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: vec![
            yu_format::script::yscm::Command {
                name: "CG".into(),
                argc: 8,
                args: ["ID", "IDNO", "FILE", "Z", "A", "SX", "SY", "MODE"]
                    .into_iter()
                    .map(|name| yu_format::script::yscm::Arg {
                        name: name.into(),
                        flag: u8::from(matches!(name, "ID" | "IDNO" | "FILE")),
                        kind: 0,
                    })
                    .collect(),
            },
            yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: 4,
                args: ["ID", "SET", "RECTPAINT", "X"]
                    .into_iter()
                    .map(|name| yu_format::script::yscm::Arg {
                        name: name.into(),
                        flag: u8::from(name == "ID"),
                        kind: 0,
                    })
                    .collect(),
            },
        ],
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    yu_gfx::ParamTable::new(yu_model::tables::YscmTable::from_format(fmt).expect("command table"))
}

fn soft_renderer() -> SoftRenderer {
    SoftRenderer::new(TextureStore::new(Box::new(MemSource::new()), Vec::new()))
}

#[test]
fn empty_canvas_composites_opaque_like_job_0x65() {
    let sdk = evidence!("empty_canvas_flag_vectors.flat.tsv");
    let game = evidence!("empty_canvas_flag_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        if !path.starts_with("aware_flag_") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    let diff = evidence!("empty_canvas_flag_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "2");
    assert_eq!(get(&diff, "leaves.0.path"), "\"aware_flag_a256.pixels\"");
    assert_eq!(get(&diff, "leaves.1.path"), "\"aware_flag_a128.pixels\"");
    for (case, alpha, rest) in [
        ("engine_flag_a256", 256, [0, 0, 0, 255]),
        ("engine_flag_a128", 128, [0, 128, 0, 255]),
    ] {
        let base = format!("{case}.");
        assert_eq!(int(get(&sdk, &format!("{base}flag7e"))), 0, "{case}: flag clear");
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_wh"))), [2, 2]);
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_0_0"))), [128, 128, 128, 0]);
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_other"))), [0, 0, 0, 255]);
        let jobs = get(&sdk, &format!("{base}jobs"));
        assert!(jobs.contains(&format!("[\"0x65\",0,{alpha},\"L\"]")), "{case}: {jobs}");
        let pixels = nested_u8(get(&sdk, &format!("{base}pixels")));
        let want = if alpha == 256 {
            [128, 128, 128, 0]
        } else {
            [64, 192, 64, 128]
        };
        assert_eq!(pixels[0..4], want, "{case}: pixel (0,0)");
        assert_eq!(pixels[4..8], rest, "{case}: pixel (1,0)");
    }
    assert!(get(&sdk, "aware_flag_a256.jobs").contains("\"0x67\""));
    assert_eq!(nested_u8(get(&sdk, "aware_flag_a256.pixels"))[0..4], [0, 254, 0, 254]);
    assert_eq!(nested_u8(get(&game, "aware_flag_a256.pixels"))[0..4], [0, 255, 0, 255]);

    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 2)));
    let s = |b: &[u8]| Value::Str(b.to_vec());
    gfx.on_event(&(cg_bg(&table, &s)));
    gfx.on_event(
        &(call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", s(b"BG")),
                arg(&table, "CGACT", "SET", Value::Int(0x00ff00)),
                arg(&table, "CGACT", "RECTPAINT", Value::Int(1)),
            ],
        )),
    );
    gfx.on_event(
        &(call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", s(b"L")),
                arg(&table, "CG", "FILE", s(b"")),
                arg(&table, "CG", "Z", Value::Int(1)),
                arg(&table, "CG", "SX", Value::Int(2)),
                arg(&table, "CG", "SY", Value::Int(2)),
                arg(&table, "CG", "A", Value::Int(128)),
            ],
        )),
    );
    gfx.on_event(&VmEvent::FrameEnd { frame: 1 });
    let layer = gfx.tree.layer(&yu_gfx::LayerId::new(b":/W0/L")).expect("L layer");
    assert!(!layer.alpha_aware, "FILE='' keeps the transparency flag clear");
    assert!(
        matches!(layer.texture, yu_gfx::TextureRef::Snapshot(_)),
        "the FILE='' fill is materialised as a frozen surface"
    );
    let mut soft = soft_renderer();
    let out = soft.render_frame(&gfx.frame());
    let px = |i: usize| -> [u8; 4] { out.surface.rgba[i * 4..i * 4 + 4].try_into().expect("pixel") };
    assert_eq!(
        &px(0)[..3],
        &[64, 192, 64],
        "A=128: the grey lands with the layer alpha"
    );
    assert_eq!(&px(1)[..3], &[0, 128, 0], "A=128: the opaque black at 50%");
    gfx.on_event(
        &(call(
            2,
            "CG",
            vec![
                arg(&table, "CG", "ID", s(b"L")),
                arg(&table, "CG", "A", Value::Int(256)),
            ],
        )),
    );
    gfx.on_event(&VmEvent::FrameEnd { frame: 2 });
    assert_eq!(
        gfx.tree.layer(&yu_gfx::LayerId::new(b":/W0/L")).expect("L layer").alpha,
        256
    );
    let out = soft.render_frame(&gfx.frame());
    let px = |i: usize| -> [u8; 4] { out.surface.rgba[i * 4..i * 4 + 4].try_into().expect("pixel") };
    assert_eq!(&px(0)[..3], &[128, 128, 128], "A=256: job 0x65 copies the pixel");
}

fn cg_bg(table: &yu_gfx::ParamTable, s: &dyn Fn(&[u8]) -> Value) -> VmEvent {
    call(
        1,
        "CG",
        vec![
            arg(table, "CG", "ID", s(b"BG")),
            arg(table, "CG", "FILE", s(b"")),
            arg(table, "CG", "Z", Value::Int(0)),
            arg(table, "CG", "SX", Value::Int(2)),
            arg(table, "CG", "SY", Value::Int(2)),
        ],
    )
}

fn rgba(text: &str) -> [u8; 4] {
    text.trim_matches(|c| c == '(' || c == ')')
        .split(", ")
        .map(|v| v.parse().expect("rgba byte"))
        .collect::<Vec<_>>()
        .try_into()
        .expect("four channels")
}

fn golden(kernel: &str, dst: [u8; 4], src: [u8; 4], d: i64, s: i64) -> [u8; 4] {
    let text = |px: [u8; 4]| format!("({})", px.map(|b| b.to_string()).join(", "));
    let evidence = repo_str!("/reverse/evidence/merge_golden_full.tsv");
    let line = evidence
        .lines()
        .skip(1)
        .find(|line| {
            let mut f = line.split('\t');
            f.next() == Some(kernel)
                && f.next().is_some()
                && f.next() == Some(text(dst).as_str())
                && f.next() == Some(text(src).as_str())
                && f.next() == Some(d.to_string().as_str())
                && f.next() == Some(s.to_string().as_str())
        })
        .unwrap_or_else(|| panic!("no {kernel} row for dst={dst:?} src={src:?} D={d} S={s}"));
    rgba(line.split('\t').nth(6).expect("golden rgba column"))
}

fn merge_one_pixel(second: bool, src_alpha: u32, dst_alpha: u32, mut lower: [u8; 4], upper: [u8; 4]) -> [u8; 4] {
    let mut lower_tex = RenderTexture {
        width: 1,
        height: 1,
        rgba: lower.to_vec(),
    };
    let upper_tex = RenderTexture {
        width: 1,
        height: 1,
        rgba: upper.to_vec(),
    };
    yu_gfx::surface::merge::apply_merge_at_layers(&mut lower_tex, &upper_tex, second, 0, 0, src_alpha, dst_alpha);
    lower.copy_from_slice(&lower_tex.rgba[..4]);
    lower
}

#[test]
fn merge_kernels_match_reverse_golden_vectors() {
    for (second, src, dst, initial, upper) in [
        (false, 256, 256, [50, 60, 70, 0], [200, 100, 50, 1]),
        (false, 256, 256, [50, 60, 70, 128], [200, 100, 50, 128]),
        (false, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
        (false, 200, 256, [50, 60, 70, 0], [200, 100, 50, 2]),
        (true, 256, 256, [50, 60, 70, 0], [200, 100, 50, 1]),
        (true, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
        (true, 128, 128, [50, 60, 70, 128], [200, 100, 50, 128]),
        (true, 1, 256, [50, 60, 70, 0], [200, 100, 50, 100]),
    ] {
        let kernel = match (second, src, dst) {
            (false, 256, _) => "0x4025e4",
            (false, _, _) => "0x402514",
            (true, 256, _) => "0x402444",
            (true, _, _) => "0x402340",
        };
        let expected = golden(kernel, initial, upper, dst, src);
        let got = merge_one_pixel(second, src as u32, dst as u32, initial, upper);
        assert_eq!(got, expected, "second={second} S={src} D={dst}");
    }
}

#[test]
fn merge_dual_probe_dispatch_matches_kernel_0x402340() {
    let overflow = repo_str!("/reverse/evidence/merge_overflow_vectors.flat.tsv");
    let probe = overflow
        .lines()
        .find_map(|l| l.strip_prefix("dual_probe\t"))
        .expect("dual_probe row");
    let probe: Vec<i64> = probe
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|v| v.parse().expect("probe byte"))
        .collect();
    let probe_px: [u8; 4] = probe
        .into_iter()
        .map(|v| u8::try_from(v).expect("u8 channel"))
        .collect::<Vec<_>>()
        .try_into()
        .expect("four probe values");
    assert_eq!(probe_px, [199, 99, 51, 255], "0x402340 direct, D = S = 256");
    for (initial, upper) in [
        ([50, 60, 70, 255], [200, 100, 50, 255]),
        ([50, 60, 70, 0], [200, 100, 50, 2]),
    ] {
        let expected = golden("0x402444", initial, upper, 256, 256);
        assert_eq!(merge_one_pixel(true, 256, 256, initial, upper), expected);
        assert_ne!(expected, golden("0x402340", initial, upper, 256, 256));
    }
    assert_eq!(
        merge_one_pixel(true, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
        [200, 100, 50, 255],
        "the merge2 dispatch takes kernel 0x402444 at S = D = 256"
    );
}

fn parse_rows(text: &str) -> Vec<Vec<i64>> {
    text.lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(|line| line.split('\t').map(|v| v.parse().expect("integer cell")).collect())
        .collect()
}

fn mm3_bits(value: i64) -> u64 {
    u64::from(if value < 0 { 0 } else { value as u32 })
}

fn run_bgra_row(m: i64, a: i64, flag7e: bool, offset: usize, dst: &mut [u8], src: &[u8], mm3: u64) -> u64 {
    let mut state = yu_gfx::surface::engine_row::MmxRowState { mm3, mm1: 0 };
    yu_gfx::surface::engine_row::blend_unmasked_engine_row(
        &yu_gfx::surface::engine_row::UnmaskedRowParams {
            mode_code: m as u8,
            job67: flag7e,
            layer_a: a as i32,
            build: yu_gfx::surface::kernels::KernelBuild::Game,
        },
        dst,
        src,
        offset,
        &mut state,
    );
    state.mm3
}

#[test]
fn engine_row_matches_game_build_evidence() {
    let mm3 = evidence!("cpu_blend_mm3_game.flat.tsv");
    let entries = ints(get(&mm3, "grid"));
    assert_eq!(entries.len(), 23040 * 7);
    let mut checked = 0;
    for (row, entry) in parse_rows(repo_str!("/reverse/evidence/cpu_blend_grid_game.tsv"))
        .iter()
        .zip(entries.chunks(7))
    {
        let [m, dst, src, a, sa, flag7e, r, g, b, al] = <[i64; 10]>::try_from(row[..10].to_vec()).unwrap();
        assert_eq!(entry[..6], [m, dst, src, a, sa, flag7e]);
        let mut dst_bgra = [dst as u8, dst as u8, dst as u8, 255u8].repeat(2);
        let src_bgra = [src as u8, src as u8, src as u8, sa as u8].repeat(2);
        run_bgra_row(m, a, flag7e == 1, 0, &mut dst_bgra, &src_bgra, mm3_bits(entry[6]));
        assert_eq!(
            &dst_bgra[..4],
            &[r as u8, g as u8, b as u8, al as u8],
            "game grid {row:?}"
        );
        checked += 1;
    }
    assert_eq!(checked, 23040);

    let row_entries = ints(get(&mm3, "rows"));
    assert_eq!(row_entries.len(), 60 * 4);
    let row_states: BTreeMap<(i64, i64, i64), u64> = row_entries
        .chunks(4)
        .map(|e| ((e[0], e[1], e[2]), mm3_bits(e[3])))
        .collect();
    type CellGrid = BTreeMap<(i64, i64, i64), BTreeMap<i64, Vec<Vec<i64>>>>;
    let mut cells_by_y: CellGrid = Default::default();
    for row in parse_rows(repo_str!("/reverse/evidence/cpu_blend_rows_game.tsv")) {
        let [m, a, flag7e, _x, y] = <[i64; 5]>::try_from(row[..5].to_vec()).unwrap();
        cells_by_y
            .entry((m, a, flag7e))
            .or_default()
            .entry(y)
            .or_default()
            .push(row);
    }
    let mut checked = 0;
    for ((m, a, flag7e), by_y) in &cells_by_y {
        let mut mm3_state = row_states.get(&(*m, *a, *flag7e)).copied().unwrap_or(0);
        for (y, pixels) in by_y {
            let mut dst_bgra: Vec<u8> = pixels.iter().flat_map(|r| r[5..9].iter().map(|&v| v as u8)).collect();
            let src_bgra: Vec<u8> = pixels.iter().flat_map(|r| r[9..13].iter().map(|&v| v as u8)).collect();
            mm3_state = run_bgra_row(
                *m,
                *a,
                *flag7e == 1,
                ((*y * 7 + 1) * 4) as usize,
                &mut dst_bgra,
                &src_bgra,
                mm3_state,
            );
            for (k, row) in pixels.iter().enumerate() {
                let raw_want: [u8; 4] = [row[13] as u8, row[14] as u8, row[15] as u8, row[16] as u8];
                let got: [u8; 4] = dst_bgra[k * 4..k * 4 + 4].try_into().unwrap();
                assert_eq!(got, raw_want, "game rows {row:?}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 1200);

    let capture = ints(get(&mm3, "capture"));
    assert_eq!(capture.len(), 28 * 5);
    let mut capture_cells: BTreeMap<(i64, i64, i64, i64), Vec<Vec<i64>>> = Default::default();
    for row in parse_rows(repo_str!("/reverse/evidence/cpu_blend_capture_game.tsv")) {
        let [w, m, a, flag7e, x] = <[i64; 5]>::try_from(row[..5].to_vec()).unwrap();
        let pixels = capture_cells.entry((w, m, a, flag7e)).or_default();
        assert_eq!(x as usize, pixels.len(), "x order");
        pixels.push(row);
    }
    let mut checked = 0;
    for ((w, m, a, flag7e), pixels) in &capture_cells {
        assert_eq!(pixels.len(), *w as usize);
        let mut dst_bgra = Vec::new();
        let mut src_bgra = Vec::new();
        for row in pixels {
            dst_bgra.extend(row[5..9].iter().map(|&v| v as u8));
            src_bgra.extend(row[9..13].iter().map(|&v| v as u8));
        }
        run_bgra_row(*m, *a, *flag7e == 1, 0, &mut dst_bgra, &src_bgra, 0);
        for (k, row) in pixels.iter().enumerate() {
            let raw_want: [u8; 4] = [row[13] as u8, row[14] as u8, row[15] as u8, row[16] as u8];
            assert_eq!(&dst_bgra[k * 4..k * 4 + 4], &raw_want, "game capture {row:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, 76);
    assert!(capture.chunks(5).all(|e| e[4] <= 0), "{capture:?}");
}

fn store_ints(store: &yu_model::value::VariableStore, r: yu_model::value::VarRef, n: usize) -> Vec<i64> {
    (0..n)
        .map(|i| {
            store
                .read(r, &[i as i64])
                .expect("int element")
                .as_int()
                .expect("int value")
        })
        .collect()
}

fn store_strs(store: &yu_model::value::VariableStore, r: yu_model::value::VarRef, n: usize) -> Vec<Vec<u8>> {
    (0..n)
        .map(|i| match store.read(r, &[i as i64]).expect("str element") {
            yu_model::value::Value::Str(b) => b,
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn var_save_evidence_sdk_matches_game_build() {
    let sdk = evidence!("p1_var_save_vectors.flat.tsv");
    let game = evidence!("p1_var_save_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    assert_eq!(get(&game, "varinfo.strtype.empty.errors"), "[[\"0x45cb10\",101450]]");
    let diff = evidence!("p1_var_save_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&check, "error_reporters.0x45cb10.game"), "\"0x45eef0\"");
    assert_eq!(get(&diff, "twins.varact"), get(&check, "handlers.84.game"));
    assert_eq!(get(&diff, "twins.varinfo"), get(&check, "handlers.85.game"));
    assert_eq!(
        get(&diff, "twins.save_serializer"),
        get(&check, "paired.save_serializer.game")
    );
}

#[test]
fn dimsize_grow_zero_fills_and_shrink_truncates_per_0474() {
    use yu_model::value::ElemType;
    use yu_model::value::VarRef;
    use yu_model::value::VarSpace;
    use yu_model::value::VariableStore;

    let evidence = evidence!("p1_var_save_vectors.flat.tsv");
    let get_ev = |path: &str| yu_test_support::evidence::get(&evidence, path);
    let values = |path: &str| -> Vec<i64> { ints(get_ev(path)) };
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1003);
    store.declare(r, ElemType::Int, &[4], &Value::Int(0));
    for (i, v) in [10, 20, 30, 40].into_iter().enumerate() {
        store.write(r, &[i as i64], &Value::Int(v)).unwrap();
    }
    let grow = "varact_arrays.dimsize_grow_4_to_6";
    let dims = values(&format!("{grow}.dims"));
    store.resize_1d(r, dims[0] as usize).unwrap();
    assert_eq!(
        store_ints(&store, r, dims[0] as usize),
        values(&format!("{grow}.values"))
    );
    let shrink = "varact_arrays.dimsize_shrink_to_3";
    let dims = values(&format!("{shrink}.dims"));
    store.resize_1d(r, dims[0] as usize).unwrap();
    assert_eq!(
        store_ints(&store, r, dims[0] as usize),
        values(&format!("{shrink}.values"))
    );
    assert!(store.read(r, &[dims[0]]).is_err());
}

#[test]
fn push_pop_shift_and_zero_the_endpoint_per_0474() {
    use yu_model::value::ElemType;
    use yu_model::value::VarRef;
    use yu_model::value::VarSpace;
    use yu_model::value::VariableStore;

    let evidence = evidence!("p1_var_save_vectors.flat.tsv");
    let get_ev = |path: &str| yu_test_support::evidence::get(&evidence, path).to_string();
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1004);
    for (key, push) in [("push_int_pos1", true), ("pop_int_pos1", false)] {
        store.declare(r, ElemType::Int, &[4], &Value::Int(0));
        for (i, v) in [10, 20, 30, 40].into_iter().enumerate() {
            store.write(r, &[i as i64], &Value::Int(v)).unwrap();
        }
        store.shift_1d(r, 1, push).unwrap();
        assert_eq!(
            store_ints(&store, r, 4),
            ints(&get_ev(&format!("varact_arrays.{key}.state.values"))),
            "{key}"
        );
    }
    let s = VarRef::new(VarSpace::Dollar, 1005);
    for (key, push) in [("push_str_pos0", true), ("pop_str_pos0", false)] {
        store.declare(s, ElemType::Str, &[3], &Value::Str(Vec::new()));
        for (i, v) in [b"aa".to_vec(), b"bb".to_vec(), b"cc".to_vec()].into_iter().enumerate() {
            store.write(s, &[i as i64], &Value::Str(v)).unwrap();
        }
        store.shift_1d(s, 0, push).unwrap();
        let raw = get_ev(&format!("varact_arrays.{key}.values"));
        let want: Vec<Vec<u8>> = raw
            .trim_matches(|c| c == '[' || c == ']')
            .split(',')
            .map(|cell| cell.trim().trim_matches('"').chars().map(|c| c as u8).collect())
            .collect();
        assert_eq!(store_strs(&store, s, 3), want, "{key}");
    }
}
