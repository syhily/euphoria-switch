use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::project::Project;
use yu_gfx::Viewport;
use yu_test_support::synthetic::write_engine_fixture;

#[test]
fn viewport_tracks_live_compositor_viewport_changes() {
    let root = std::env::temp_dir().join(format!("yu-live-viewport-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_engine_fixture(&root).unwrap();

    let project = Project::discover(&root, None).unwrap();
    let opts = EngineOptions {
        render: true,
        ..EngineOptions::default()
    };
    let tuning = opts.tuning;
    let mut engine = Engine::with_renderer(project, opts, move |store| {
        yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
    })
    .unwrap();
    engine.tick().unwrap();

    let narrow = Viewport::new(1024, 768);
    let wide = Viewport::new(1280, 768);
    engine.state.as_ref().unwrap().borrow_mut().set_viewport(narrow);
    assert_eq!(engine.viewport(), narrow);
    engine.tick().unwrap();
    assert_eq!(engine.viewport(), narrow);

    engine.state.as_ref().unwrap().borrow_mut().set_viewport(wide);
    assert_eq!(engine.viewport(), wide);
    engine.tick().unwrap();
    assert_eq!(engine.viewport(), wide);
    assert_eq!(engine.render.last_frame.as_ref().unwrap().viewport, wide);

    let borrowed = engine.gfx_state().unwrap();
    assert_eq!(engine.viewport(), wide);
    drop(borrowed);

    engine.state.as_ref().unwrap().borrow_mut().set_viewport(narrow);
    assert_eq!(engine.viewport(), narrow);

    let _ = std::fs::remove_dir_all(&root);
}
