use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::project::Project;
use yu_test_support::synthetic::write_engine_fixture;

#[test]
fn quad_compositor_tuning_is_rejected() {
    let root = std::env::temp_dir().join(format!("yu-quad-disabled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_engine_fixture(&root).unwrap();

    let project = Project::discover(&root, None).unwrap();
    let opts = EngineOptions {
        tuning: yu_render::core::RenderTuning {
            exact_compute: false,
            ..EngineOptions::default().tuning
        },
        ..EngineOptions::default()
    };
    let tuning = opts.tuning;
    let err = Engine::with_renderer(project, opts, move |store| {
        yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
    })
    .err()
    .expect("quad tuning must be rejected");
    assert!(err.message.contains("exact_compute"), "unexpected error: {err}");

    let _ = std::fs::remove_dir_all(&root);
}
