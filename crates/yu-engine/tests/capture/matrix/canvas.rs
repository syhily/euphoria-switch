use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::arg;
use crate::call;
use crate::matrix::runner::Runner;
use crate::matrix::step::check_report;
use crate::screen_copy_table;

#[test]
fn empty_canvas_composites_opaque_like_job_0x65() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::nested_u8;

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
    let cg = |args: Vec<(&str, Value)>| {
        call(
            1,
            "CG",
            args.into_iter().map(|(k, v)| arg(&table, "CG", k, v)).collect(),
        )
    };
    let s = |b: &[u8]| Value::Str(b.to_vec());
    gfx.on_event(
        &(cg(vec![
            ("ID", s(b"BG")),
            ("FILE", s(b"")),
            ("Z", Value::Int(0)),
            ("SX", Value::Int(2)),
            ("SY", Value::Int(2)),
        ])),
    );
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
        &(cg(vec![
            ("ID", s(b"L")),
            ("FILE", s(b"")),
            ("Z", Value::Int(1)),
            ("SX", Value::Int(2)),
            ("SY", Value::Int(2)),
            ("A", Value::Int(128)),
        ])),
    );
    gfx.on_event(&(VmEvent::FrameEnd { frame: 1 }));
    let layer = gfx.layer(&yu_gfx::LayerId::new(b":/W0/L")).unwrap();
    assert!(!layer.alpha_aware, "FILE='' keeps the transparency flag clear");
    assert!(
        matches!(layer.texture, yu_gfx::TextureRef::Snapshot(_)),
        "the FILE='' fill is materialised as a frozen surface"
    );
    let mut runner = Runner::new(false);
    let out = runner.soft.render_frame(&gfx.frame());
    check_report(&out.report).unwrap();
    let px = |i: usize| -> [u8; 4] { out.surface.rgba[i * 4..i * 4 + 4].try_into().unwrap() };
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
    gfx.on_event(&(VmEvent::FrameEnd { frame: 2 }));
    assert_eq!(gfx.layer(&yu_gfx::LayerId::new(b":/W0/L")).unwrap().alpha, 256);
    let mut runner = Runner::new(false);
    let out = runner.soft.render_frame(&gfx.frame());
    check_report(&out.report).unwrap();
    let px = |i: usize| -> [u8; 4] { out.surface.rgba[i * 4..i * 4 + 4].try_into().unwrap() };
    assert_eq!(&px(0)[..3], &[128, 128, 128], "A=256: job 0x65 copies the pixel");
}
