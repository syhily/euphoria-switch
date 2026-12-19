use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::Viewport;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::matrix::Change::H;
use crate::matrix::Change::Paint;
use crate::matrix::Model;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::Rotate;
use crate::matrix::Step::Scale;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Show;
use crate::matrix::legal_steps::legal;
use crate::matrix::runner::Runner;
use crate::matrix::step::Failure;
use crate::matrix::step::check_history;
use crate::matrix::step::check_report;
use crate::matrix::step::check_state;
use crate::matrix::step::compare;
use crate::matrix::step_event::event;

#[test]
fn screen_snapshot_uses_command_pixels_and_survives_source_deletion() {
    let mut runner = Runner::new(false);
    for attrs in [true, false] {
        let steps = [
            Canvas(0, (3, 3)),
            Modify(0, Paint(1, 0xff0000, None)),
            Render,
            Modify(0, Paint(1, 0x00ff00, None)),
            ScreenTile(1, -1),
            Modify(1, Paint(1, 0x0000ff, None)),
            ScreenCopy(attrs),
            End(0),
            End(1),
            Render,
        ];
        assert!(legal(&steps));
        let mut model = Model::new((3, 3), 0);
        for step in steps {
            model.execute(step).unwrap();
        }
        let green = [0, 255, 0, 255];
        let blue = [0, 0, 255, 255];
        assert_eq!(
            model.layers[3],
            Some([green, blue, blue, green, green, green, green, green, green].concat())
        );
        runner.run((3, 3), 0, &steps).unwrap();
    }
}

#[test]
fn screen_copy_is_the_composition_at_the_command_after_the_ea_flush() {
    let mut runner = Runner::new(false);
    let background = [0, 0, 255, 255];
    for hide in [true, false] {
        let mut steps = vec![
            Canvas(0, (3, 3)),
            Modify(0, Paint(1, 0x0000ff, None)),
            ScreenTile(0, 0),
            Modify(1, Paint(1, 0xff0000, None)),
            Render,
        ];
        if hide {
            steps.push(Show(1, false));
        } else {
            steps.extend([Modify(1, Paint(1, 0x00ff00, None))]);
        }
        steps.extend([ScreenCopy(false), End(0), End(1), Render]);
        for (n, step) in steps.iter().enumerate() {
            assert!(legal(&steps[..=n]), "illegal at {n}: {step:?}");
        }
        let mut model = Model::new((3, 3), 0);
        for step in &steps {
            model.execute(*step).unwrap();
        }
        let mut expected = [background; 9];
        if !hide {
            for at in [0, 1, 3, 4] {
                expected[at] = [0, 255, 0, 255];
            }
        }
        assert_eq!(
            model.layers[3],
            Some(expected.iter().flat_map(|px| px.iter().copied()).collect()),
            "{steps:?}"
        );
        runner.run((3, 3), 0, &steps).unwrap();
    }
}

#[test]
fn scale_reuse_follows_the_input_texture_not_a_recycled_buffer_address() {
    let steps = [
        Create(0),
        Copy(0, 1, true, None),
        Copy(0, 2, false, Some([-1, -1, 4, 0])),
        Copy(1, 3, false, None),
        Modify(3, Paint(1, 3444683611, Some([-2, -1, -1, 2]))),
        Scale(2, (6, 7), false, None),
        Render,
        Copy(3, 2, false, Some([2, 2, 4, 2])),
        Modify(3, Paint(1, 2459424661, Some([3, -2, 3, 2]))),
        Copy(2, 3, true, None),
        Scale(2, (4, 1), false, None),
        Rotate(3, 180),
        Render,
        Modify(0, Paint(1, 3258439103, Some([0, 1, 1, 3]))),
        Copy(0, 3, false, None),
        Modify(0, H),
        Copy(0, 3, true, Some([-1, 3, -1, 5])),
        Scale(0, (2, 3), false, Some([-1, 0, 4, 2])),
        ScaleTo(0, 2, (4, 1), false, None),
    ];
    assert!(legal(&steps));
    Runner::new(false)
        .run((4, 4), 47_118_280, &steps)
        .unwrap_or_else(|err| panic!("{err:?}"));
}

#[test]
fn reject_skips_unsupported_commands_and_pixel_corruption() {
    let mut runner = Runner::new(false);
    let gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut report = runner.soft.render_frame(&gfx.frame()).report;
    report.skipped_ops_total = 1;
    assert_eq!(check_report(&report), Err(Failure::Skipped(1)));
    assert!(matches!(
        compare(0, &[0; 4], &[0, 0, 0, 1]),
        Err(Failure::Pixel { offset: 3, .. })
    ));
    let mut gfx = gfx;
    for ev in [
        event(&runner.table, 1, Create(0)),
        call(
            1,
            "CGACT",
            vec![
                arg(&runner.table, "CGACT", "ID", Value::Str(b"A".to_vec())),
                arg(&runner.table, "CGACT", "HORIZONTAL", Value::Int(1)),
                arg(&runner.table, "CGACT", "X", Value::Int(1)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    assert!(matches!(check_state(&gfx), Err(Failure::Unsupported(_))));
    assert_eq!(check_history(1), Err(Failure::History(1)));
}
