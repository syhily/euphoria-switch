#![allow(clippy::unwrap_used)]

use yu_sound::MemoryLoader;
use yu_sound::state::Layer;
use yu_sound::state::LoadOutcome;
use yu_sound::state::QUERY_FIELDS_IN_ORDER;
use yu_sound::state::SoundState;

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
    let mut cached_stream = cached.stream.as_ref().unwrap().lock().unwrap();
    let mut direct_stream = direct.stream.as_ref().unwrap().lock().unwrap();
    let cached_stream = &mut *cached_stream;
    let direct_stream = &mut *direct_stream;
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

fn tone_wav(frames: u32, rate: u32) -> Vec<u8> {
    let data = frames * 4;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    out.resize(44 + data as usize, 0);
    out
}

fn play_cmd(id: &[u8], file: Option<&[u8]>, play: i64) -> yu_sound::SoundCommand {
    yu_sound::SoundCommand {
        id: id.to_vec(),
        file: file.map(<[u8]>::to_vec),
        file_present: file.is_some(),
        play: Some(play),
        ..yu_sound::SoundCommand::default()
    }
}

#[test]
fn has_active_audio_tracks_play_pause_stop_and_movie() {
    let mut loader = MemoryLoader::new();
    loader.insert(b"voice/a.wav".to_vec(), tone_wav(4800, 48_000));
    let mut state = SoundState::new(Box::new(loader));
    assert!(!state.has_active_audio());

    state.apply_sound(&play_cmd(b"a", Some(b"voice/a.wav"), 0));
    assert!(!state.has_active_audio(), "loaded-only layer must not be active");

    state.apply_sound(&play_cmd(b"a", None, 1));
    assert!(state.has_active_audio(), "PLAY=1 must be active");

    let mut pause = play_cmd(b"a", None, 1);
    pause.play = None;
    pause.pause = Some(1);
    state.apply_sound(&pause);
    assert!(!state.has_active_audio(), "paused layer must not be active");

    pause.pause = Some(0);
    state.apply_sound(&pause);
    assert!(state.has_active_audio(), "resumed layer must be active again");

    state.apply_sound(&play_cmd(b"a", None, 0));
    assert!(!state.has_active_audio(), "PLAY=0 must return to idle");

    state.movie_audio_set_playing(true);
    assert!(state.has_active_audio(), "playing movie audio must be active");
    state.movie_audio_clear();
    assert!(!state.has_active_audio(), "clearing movie audio must stop activity");
}

#[test]
fn sound_host_periodic_events_never_wait_for_the_mixer_lock() {
    let state = std::sync::Arc::new(std::sync::Mutex::new(SoundState::new(Box::new(MemoryLoader::new()))));
    let yscm = yu_model::tables::YscmTable::from_format(yu_format::script::yscm::CommandTable {
        version: 0,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0u8; yu_format::script::yscm::KEY_TABLE_BYTES]),
    })
    .unwrap();
    let mut host = yu_sound::SoundHost::new(std::sync::Arc::clone(&state), yscm);
    let held = state.lock().unwrap();
    let (done, finished) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        use yu_model::event::SoundHost as _;

        host.apply_event(&yu_model::event::VmEvent::FrameStart { frame: 7 });
        host.advance(16);
        done.send(()).unwrap();
    });
    assert!(
        finished.recv_timeout(std::time::Duration::from_secs(2)).is_ok(),
        "frame and clock events must skip a busy mixer instead of waiting for its lock"
    );
    drop(held);
    worker.join().unwrap();
}
