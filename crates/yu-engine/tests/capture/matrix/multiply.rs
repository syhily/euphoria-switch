use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::Viewport;
use yu_model::value::Value;
use yu_test_support::evidence;
use yu_test_support::repo_str;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::matrix::Step::Child;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::Mode;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Tint;
use crate::matrix::affine::cases;
use crate::matrix::runner::Runner;
use crate::matrix::step::check_state;
use crate::matrix::step::empty_store;
use crate::matrix::step_event::event;

#[test]
fn empty_multiply_group_does_not_clear_parent_alpha() {
    let mut runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    gfx.set_resident_assets(runner.soft.textures().resident_assets());
    runner.publish_bitmap(0x123456);
    for step in [
        Child(0, 0, 0, 0, true),
        Tint(0, 0x173651),
        NestedImage(false, 0x123456, 0, 0),
        PlaceGroup(false, 0, 0, 1, true),
        Mode(false, 3),
    ] {
        super::send_step(&mut gfx, &runner.table, 1, (3, 3), step);
    }
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&runner.table, "CG", "ID", Value::Str(b"panel/sub/pic".to_vec())),
                arg(&runner.table, "CG", "E", Value::Int(0)),
            ],
        ),
        event(&runner.table, 1, GroupCopy(3, false, None)),
    ] {
        gfx.on_event(&ev);
    }
    check_state(&gfx).unwrap();
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    let result = capture.capture(&gfx, b"D").unwrap().unwrap();
    assert_eq!(&result.rgba[..4], &[0x17, 0x36, 0x51, 255]);
}

#[test]
fn fixed_blends_freeze_in_order() {
    cases(&mut Runner::new(false));
}

fn parse(text: &str) -> Vec<Vec<i64>> {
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
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;

    let mm3 = evidence!("cpu_blend_mm3_game.flat.tsv");
    let entries = ints(get(&mm3, "grid"));
    assert_eq!(entries.len(), 23040 * 7);
    let mut checked = 0;
    for (row, entry) in parse(repo_str!("/reverse/evidence/cpu_blend_grid_game.tsv"))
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
    let row_states: std::collections::BTreeMap<(i64, i64, i64), u64> = row_entries
        .chunks(4)
        .map(|e| ((e[0], e[1], e[2]), mm3_bits(e[3])))
        .collect();
    type CellGrid = std::collections::BTreeMap<(i64, i64, i64), std::collections::BTreeMap<i64, Vec<Vec<i64>>>>;
    let mut cells_by_y: CellGrid = Default::default();
    for row in parse(repo_str!("/reverse/evidence/cpu_blend_rows_game.tsv")) {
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
    let mut capture_cells: std::collections::BTreeMap<(i64, i64, i64, i64), Vec<Vec<i64>>> = Default::default();
    for row in parse(repo_str!("/reverse/evidence/cpu_blend_capture_game.tsv")) {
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
            dst_bgra.extend_from_slice(&row[5..9].iter().map(|&v| v as u8).collect::<Vec<_>>());
            src_bgra.extend_from_slice(&row[9..13].iter().map(|&v| v as u8).collect::<Vec<_>>());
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
