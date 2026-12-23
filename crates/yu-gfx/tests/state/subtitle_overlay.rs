use yu_gfx::RectI;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::MovieOverlay;
use yu_gfx::layer::SubtitleOverlay;
use yu_gfx::op::Op;
use yu_gfx::pass::PassTarget;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;

fn state() -> GfxState {
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

fn subtitle() -> SubtitleOverlay {
    SubtitleOverlay {
        asset: b":subtitle/current".to_vec(),
        rect: RectI {
            x: 312,
            y: 700,
            width: 400,
            height: 40,
        },
    }
}

#[test]
fn normal_frame_draws_subtitle_topmost() {
    let mut state = state();
    state.set_subtitle_overlay(Some(subtitle()));
    let frame = state.frame();
    let screen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Screen)
        .expect("the screen pass");
    let Some(Op::Layer(last)) = screen.ops.last() else {
        panic!("subtitles should be the screen pass's last op");
    };
    assert_eq!(last.id.display(), ":/SUBTITLE");

    assert_eq!(
        frame.layers.last().unwrap().id.display(),
        ":/SUBTITLE",
        "the subtitle layer should be last in f.layers (max z)"
    );
}

#[test]
fn movie_frame_draws_subtitle_above_movie() {
    let mut state = state();
    state.set_movie_overlay(Some(MovieOverlay {
        asset: b":movie/current".to_vec(),
        rect: RectI {
            x: 0,
            y: 0,
            width: 1024,
            height: 768,
        },
    }));
    state.set_subtitle_overlay(Some(subtitle()));
    let frame = state.frame();
    assert!(frame.layers.iter().any(|l| l.id.display() == ":/MOVIE"));
    let last = frame.layers.last().unwrap();
    assert_eq!(last.id.display(), ":/SUBTITLE");
    assert_eq!(frame.passes.len(), 1, "movie mode is still a single screen pass");
    assert_eq!(frame.passes[0].ops.len(), 2, "movie layer + subtitle layer");
}

#[test]
fn subtitle_layer_uses_pixel_alpha() {
    let mut state = state();
    state.set_subtitle_overlay(Some(subtitle()));
    let frame = state.frame();
    let sub = frame
        .layers
        .iter()
        .find(|l| l.id.display() == ":/SUBTITLE")
        .expect("subtitle layer");
    assert!(
        sub.alpha_aware,
        "subtitle overlay is an alpha-blended RGBA texture; alpha_aware=false copies transparent pixels as opaque black"
    );
}

#[test]
fn clearing_subtitle_removes_layer() {
    let mut state = state();
    state.set_subtitle_overlay(Some(subtitle()));
    state.set_subtitle_overlay(None);
    let frame = state.frame();
    assert!(!frame.layers.iter().any(|l| l.id.display() == ":/SUBTITLE"));
}

#[test]
fn snapshot_capture_excludes_subtitle() {
    let mut state = state();
    state.set_subtitle_overlay(Some(subtitle()));
    if let Some(snapshot) = state.capture_screen_snapshot() {
        assert!(
            snapshot.layer_ids.iter().all(|id| id.display() != ":/SUBTITLE"),
            "screen snapshots must not include the subtitle layer"
        );
    }
}
