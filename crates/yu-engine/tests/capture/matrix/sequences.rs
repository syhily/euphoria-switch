use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_vfs::SharedMem;

use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::NAMES;
use crate::matrix::SIZES;
use crate::matrix::Step;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::Show;
use crate::matrix::fixtures::fixture;
use crate::matrix::generate_steps::minimize;
use crate::matrix::runner::Runner;
use crate::matrix::seeds::run_seed;
use crate::matrix::step::check_state;
use crate::matrix::step::empty_store;
use crate::matrix::step_event::event;
use crate::screen_copy_table;

#[test]
#[ignore = "replay one saved matrix seed; optional GPU"]
fn replay_seed() {
    let seed = std::env::var("YU_MATRIX_SEED")
        .unwrap_or_else(|_| "42".into())
        .parse()
        .expect("numeric seed");
    let gpu = std::env::var("YU_MATRIX_GPU").as_deref() == Ok("1");
    run_seed(&mut Runner::new(gpu), seed);
}

#[test]
fn reversible_operations_restore_the_original() {
    let table = screen_copy_table();
    for (w, h) in SIZES {
        for seed in 0..64 {
            let mut store = empty_store();
            let original = fixture(w, h, seed, 0);
            let rotated = original.chunks_exact(4).rev().flatten().copied().collect::<Vec<_>>();
            store.insert_rgba(NAMES[0], w as u32, h as u32, original.clone());
            let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(w as u32, h as u32)));
            gfx.set_resident_assets(store.resident_assets());
            gfx.set_asset_size(
                NAMES[0],
                SizeU32 {
                    width: w as u32,
                    height: h as u32,
                },
            );
            let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
            let mut apply = |steps: &[Step]| {
                for &step in steps {
                    gfx.consume_events(&[event(&table, 1, step)]);
                    check_state(&gfx).unwrap();
                }
                capture.capture(&gfx, NAMES[1]).unwrap().unwrap().rgba
            };
            assert_eq!(apply(&[Create(0), Copy(0, 1, true, None), End(0)]), original);
            for op in [H, V, Invert] {
                assert_eq!(
                    apply(&[Modify(1, op), Modify(1, op)]),
                    original,
                    "seed={seed}, op={op:?}"
                );
            }
            assert_eq!(apply(&[Modify(1, H), Modify(1, V)]), rotated);
            let recolor = Modify(1, Paint(3, 0x71325476, Some([1, 0, w as i64, 1])));
            let painted = apply(&[recolor]);
            assert_eq!(apply(&[recolor]), painted);
            let alpha = apply(&[Modify(1, Paint(2, 160, Some([0, 0, w as i64, h as i64])))]);
            for (a, b) in alpha.chunks_exact(4).zip(painted.chunks_exact(4)) {
                assert_eq!(&a[..3], &b[..3]);
                assert_eq!(a[3], 160);
            }
        }
    }
}

#[test]
fn shrink_preserves_legal_inputs() {
    let minimal = minimize(
        vec![Create(0), Copy(0, 1, false, None), Show(1, false), Modify(1, H), Render],
        |trial| trial.iter().any(|s| matches!(s, Modify(1, H))),
    );
    assert!(matches!(minimal.as_slice(), [Create(0), Copy(0, 1, ..), Modify(1, H)]));
}
