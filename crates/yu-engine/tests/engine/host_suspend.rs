use std::sync::Arc;
use std::sync::Mutex;

use yu_engine::engine::AudioOut;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::project::Project;
use yu_sound::SoundState;

#[derive(Default)]
struct RecordingAudio {
    suspended: Arc<Mutex<Vec<bool>>>,
}

impl AudioOut for RecordingAudio {
    fn attach(&mut self, _state: Arc<Mutex<SoundState>>) {}

    fn detach(&mut self) {}

    fn set_suspended(&mut self, suspended: bool) {
        self.suspended.lock().unwrap().push(suspended);
    }
}

#[test]
fn host_suspension_releases_inputs_and_notifies_audio_out() {
    let root = std::env::temp_dir().join(format!("yu-host-suspend-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    let project = Project::discover(&root, None).unwrap();
    let opts = EngineOptions {
        render: false,
        ..EngineOptions::default()
    };
    let tuning = opts.tuning;
    let mut engine = Engine::with_renderer(project, opts, move |store| {
        yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
    })
    .unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    engine.attach_audio(Box::new(RecordingAudio {
        suspended: Arc::clone(&calls),
    }));

    assert!(!engine.is_suspended());
    engine.set_input("KEY_SPACE", true);
    engine.set_input("MOUSE_L", true);
    engine.tick().unwrap();
    assert!(engine.input_counter(32).unwrap() > 0);
    assert!(engine.input_counter(1).unwrap() > 0);

    engine.set_host_suspended(true);
    assert!(engine.is_suspended());
    engine.tick().unwrap();
    assert!(engine.input_counter(32).unwrap() <= 0);
    assert!(engine.input_counter(1).unwrap() <= 0);

    engine.set_input("MOUSE_L", true);
    engine.set_host_suspended(false);
    assert_eq!(calls.lock().unwrap().as_slice(), &[true, false]);

    engine.set_host_suspended(false);
    assert_eq!(calls.lock().unwrap().as_slice(), &[true, false]);

    let _ = std::fs::remove_dir_all(&root);
}
