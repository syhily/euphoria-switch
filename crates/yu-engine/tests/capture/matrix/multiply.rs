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
use crate::matrix::blend::Job;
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

fn bytes(value: i64) -> [u32; 4] {
    let value = if value < 0 { 0 } else { value as u32 };
    [
        (value >> 16) & 0xff,
        (value >> 8) & 0xff,
        value & 0xff,
        (value >> 24) & 0xff,
    ]
}

fn rgba(px: [u8; 4]) -> [u8; 4] {
    [px[2], px[1], px[0], px[3]]
}

fn uses_mm3(mode: i64, alpha: i64, pixel_alpha: bool) -> bool {
    mode == 0 && pixel_alpha && alpha >= 256
}

#[test]
fn job_matches_game_build_evidence() {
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
        assert_eq!(
            entry[..6],
            [m, dst, src, a, sa, flag7e],
            "mm3 entries follow the grid order"
        );
        let mut job = Job::new(m, a, flag7e == 1, 0, 2).with_mm3(bytes(entry[6]));
        assert_eq!(
            job.blend(
                [dst as u8, dst as u8, dst as u8, 255],
                [src as u8, src as u8, src as u8, sa as u8]
            ),
            [r as u8, g as u8, b as u8, al as u8],
            "game grid {row:?}"
        );
        checked += 1;
    }
    assert_eq!(checked, 23040);

    let row_entries = ints(get(&mm3, "rows"));
    assert_eq!(row_entries.len(), 60 * 4);
    let row_states: std::collections::BTreeMap<(i64, i64, i64), [u32; 4]> = row_entries
        .chunks(4)
        .map(|e| ((e[0], e[1], e[2]), bytes(e[3])))
        .collect();
    type BlendRows = std::collections::BTreeMap<i64, Vec<Vec<i64>>>;
    let mut cells: std::collections::BTreeMap<(i64, i64, i64), BlendRows> = Default::default();
    for row in parse(repo_str!("/reverse/evidence/cpu_blend_rows_game.tsv")) {
        let [m, a, flag7e, _x, y] = <[i64; 5]>::try_from(row[..5].to_vec()).unwrap();
        let rows = cells.entry((m, a, flag7e)).or_default().entry(y).or_default();
        rows.push(row);
        rows.sort_by_key(|row| row[3]);
    }
    let mut checked = 0;
    for ((m, a, flag7e), by_y) in &cells {
        let mut state = row_states.get(&(*m, *a, *flag7e)).copied().unwrap_or([0; 4]);
        for (y, pixels) in by_y {
            let mut job = Job::new(*m, *a, *flag7e == 1, ((*y * 7 + 1) * 4) as usize, 5).with_mm3(state);
            for row in pixels {
                let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
                let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
                assert_eq!(
                    job.blend(rgba(px[0..4].try_into().unwrap()), rgba(px[4..8].try_into().unwrap())),
                    rgba(<[u8; 4]>::try_from(want).unwrap()),
                    "game rows {row:?}"
                );
                checked += 1;
            }
            if uses_mm3(*m, *a, *flag7e == 1) {
                state = job.mm3();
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
        let mut job = Job::new(*m, *a, *flag7e == 1, 0, *w as usize);
        for row in pixels {
            let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
            let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
            assert_eq!(
                job.blend(rgba(px[0..4].try_into().unwrap()), rgba(px[4..8].try_into().unwrap())),
                rgba(<[u8; 4]>::try_from(want).unwrap()),
                "game capture {row:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 76);
    assert!(capture.chunks(5).all(|e| e[4] <= 0), "{capture:?}");
}
