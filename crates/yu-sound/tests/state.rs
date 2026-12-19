use yu_sound::MemoryLoader;
use yu_sound::state::Layer;
use yu_sound::state::SoundState;
use yu_sound::state::*;

#[test]
fn query_field_order_is_an_inverse_mapping() {
    assert_eq!(QUERY_FIELDS_IN_ORDER.len(), 22);
    for (index, field) in QUERY_FIELDS_IN_ORDER.iter().enumerate() {
        assert_eq!(usize::from(field.order()), index, "{field:?}");
    }
}

fn prewarm_loader() -> MemoryLoader {
    let mut loader = MemoryLoader::new();
    loader.insert(
        b"se/prewarm.ogg".to_vec(),
        include_bytes!("test_fixtures/prewarm.bin").to_vec(),
    );
    loader
}

fn loaded_layer(state: &mut SoundState) -> Layer {
    let mut layer = Layer::new();
    assert_eq!(state.load_file(&mut layer, b"se/prewarm"), LoadOutcome::Loaded);
    layer
}

#[test]
fn prewarmed_vorbis_stream_preserves_decoder_position() {
    let mut warmer = SoundState::new(Box::new(prewarm_loader()));
    let prewarmed = warmer.prewarm_file(b"se/prewarm").unwrap();
    let mut cached_state = SoundState::new(Box::new(prewarm_loader()));
    cached_state.install_prewarmed(prewarmed);
    let cached = loaded_layer(&mut cached_state);
    assert_eq!(cached_state.prewarm_hits(), 1);

    let mut direct_state = SoundState::new(Box::new(prewarm_loader()));
    let direct = loaded_layer(&mut direct_state);
    let mut cached_stream = cached.stream.borrow_mut();
    let mut direct_stream = direct.stream.borrow_mut();
    let cached_stream = cached_stream.as_mut().unwrap();
    let direct_stream = direct_stream.as_mut().unwrap();
    assert!(cached_stream.covers(72_000));
    assert_eq!(cached_stream.total_frames(), 96_000);
    assert_eq!(direct_stream.total_frames(), 96_000);

    for frame in 0..direct_stream.total_frames() {
        if frame % 480 == 0 {
            let keep = frame.saturating_sub(12_000);
            cached_stream.discard_before(keep);
            direct_stream.discard_before(keep);
        }
        for channel in 0..usize::from(direct_stream.channels()) {
            assert_eq!(
                cached_stream.sample(frame, channel),
                direct_stream.sample(frame, channel),
                "frame={frame} channel={channel}"
            );
        }
    }
}

#[test]
fn sound_state_lock_recovers_after_poisoning() {
    use std::sync::Arc;
    use std::sync::Mutex;

    let mutex = Arc::new(Mutex::new(SoundState::new(Box::new(MemoryLoader::new()))));
    let worker = {
        let mutex = Arc::clone(&mutex);
        std::thread::spawn(move || {
            let mut guard = SoundState::lock(&mutex);
            guard.set_external_clock(true);
            panic!("poison sound state deliberately");
        })
    };
    assert!(worker.join().is_err());
    assert!(mutex.is_poisoned());
    let recovered = SoundState::lock(&mutex);
    assert!(recovered.external_clock());
}
