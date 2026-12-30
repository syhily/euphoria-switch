#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use yu_sound::MemoryLoader;
use yu_sound::SoundCommand;
use yu_sound::SoundMixer;
use yu_sound::SoundState;
use yu_sound::mixer::pan_hundredths_db;
use yu_sound::state::QueryField;
use yu_sound::stream::Stream;
use yu_test_support::evidence;
use yu_test_support::evidence::get;

const PREWARM_OGG: &[u8] = include_bytes!("test_fixtures/prewarm.bin");

fn playing_ogg_state() -> (Arc<Mutex<SoundState>>, u32) {
    let mut loader = MemoryLoader::new();
    loader.insert(b"se/prewarm.ogg".to_vec(), PREWARM_OGG.to_vec());
    let state = Arc::new(Mutex::new(SoundState::new(Box::new(loader))));
    {
        let mut state = state.lock().unwrap();
        state.set_external_clock(true);
        state.set_async_decode(true);
        state.apply_sound(&SoundCommand {
            id: b"voice".to_vec(),
            file: Some(b"se/prewarm".to_vec()),
            file_present: true,
            play: Some(1),
            ..SoundCommand::default()
        });
    }
    let rate = match state.lock().unwrap().query(b"voice", &[QueryField::Sampling]) {
        Ok(yu_model::value::Value::Int(rate)) => rate as u32,
        other => panic!("SOUNDINFO SAMPLING returned {other:?}"),
    };
    (state, rate)
}

fn layer_stream(state: &Mutex<SoundState>, id: &[u8]) -> Arc<Mutex<Stream>> {
    Arc::clone(state.lock().unwrap().layer(id).unwrap().stream.as_ref().unwrap())
}

#[test]
fn staged_mixer_output_matches_sequential_decode_without_rt_silence() {
    let (state, rate) = playing_ogg_state();
    let meta = yu_sound::meta::probe(b"se/prewarm.ogg", PREWARM_OGG).expect("probe ogg");
    let mut reference =
        Stream::ogg(b"se/prewarm.ogg".to_vec(), PREWARM_OGG.to_vec(), &meta).expect("create ogg stream");

    const BLOCK: usize = 1024;
    const BLOCKS: usize = 40;
    let mut mixer = SoundMixer::default();
    let mut out = vec![0.0f32; BLOCK * 2];
    for block in 0..BLOCKS {
        out.fill(0.0);
        mixer.render_and_advance(&state, &mut out, rate, 2);
        for f in 0..BLOCK {
            let frame = (block * BLOCK + f) as u64;
            let expected_l = f32::from(reference.sample(frame, 0).expect("left sample")) / 32768.0;
            let expected_r = f32::from(reference.sample(frame, 1).expect("right sample")) / 32768.0;
            assert!(
                (out[f * 2] - expected_l).abs() < 1e-6,
                "block={block} frame={frame} left"
            );
            assert!(
                (out[f * 2 + 1] - expected_r).abs() < 1e-6,
                "block={block} frame={frame} right"
            );
        }
    }
    let state = state.lock().unwrap();
    assert_eq!(
        state.rt_silence_samples(),
        0,
        "the decode phase must cover every block before mixing"
    );
    assert_eq!(
        state.layer(b"voice").unwrap().position_ms(),
        (BLOCKS * BLOCK * 1000) as i64 / i64::from(rate)
    );
}

#[test]
fn staged_mixer_decodes_without_holding_the_state_lock() {
    let (state, rate) = playing_ogg_state();
    let stream = layer_stream(&state, b"voice");
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let holder = {
        let state = Arc::clone(&state);
        thread::spawn(move || {
            let _busy = stream.lock().unwrap();
            held_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            SoundState::try_lock(&state).is_some()
        })
    };
    held_rx.recv().unwrap();

    let mut mixer = SoundMixer::default();
    let mixing = {
        let state = Arc::clone(&state);
        thread::spawn(move || {
            let mut out = vec![0.0f32; 1024 * 2];
            mixer.render_and_advance(&state, &mut out, rate, 2);
        })
    };
    thread::sleep(Duration::from_millis(100));
    release_tx.send(()).unwrap();
    assert!(
        holder.join().unwrap(),
        "the state lock must stay free while the mixer waits on a stream lock to decode"
    );
    mixing.join().unwrap();
    assert_eq!(state.lock().unwrap().rt_silence_samples(), 0);
}

#[test]
fn main_thread_sound_access_skips_a_stream_busy_decoding() {
    let (state, _rate) = playing_ogg_state();
    let stream = layer_stream(&state, b"voice");
    let _busy = stream.lock().unwrap();
    let (done, finished) = mpsc::channel();
    let worker = {
        let state = Arc::clone(&state);
        thread::spawn(move || {
            let mut state = state.lock().unwrap();
            let data_left = state.query(b"voice", &[QueryField::DataLeft]).unwrap();
            state.advance(16);
            done.send(data_left).unwrap();
        })
    };
    let data_left = finished
        .recv_timeout(Duration::from_secs(2))
        .expect("SOUNDINFO and the clock tick must skip a stream the mixer is decoding into");
    assert_eq!(data_left, yu_model::value::Value::Int(-1));
    worker.join().unwrap();
}

#[test]
fn pan_out_of_range_resets_to_center_per_0474() {
    let evidence = evidence!("p2_system_media_vectors.flat.tsv");
    let mut checked = 0;
    for (path, _) in &evidence {
        let Some(rest) = path.strip_prefix("sound_and_movie_volume_pan.pan_db_hundredths.") else {
            continue;
        };
        let pan: i64 = rest.parse().expect("pan value");
        let want: i64 = get(&evidence, path).parse().expect("dB hundredths");
        assert_eq!(pan_hundredths_db(pan), want, "PAN={pan}");
        checked += 1;
    }
    assert_eq!(checked, 9);
}

#[test]
fn system_media_vectors_are_identical_on_the_game_build() {
    let sdk = evidence!("p2_system_media_vectors.flat.tsv");
    let game = evidence!("p2_system_media_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p2_system_media_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "9");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, cmd) in [
        ("system", "23"),
        ("systeminfo", "35"),
        ("mouse", "55"),
        ("movie", "58"),
        ("task", "79"),
        ("ymv", "93"),
        ("fileinfo", "16"),
        ("system_display", "76"),
        ("task_cmd", "77"),
    ] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("handlers.{cmd}.game"))
        );
    }
    for twin in ["sound_volume", "movie_volume", "sound_pan", "path_resolver"] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("paired.{twin}.game"))
        );
    }
    assert_eq!(get(&diff, "twins.vfs_lookup"), get(&check, "derived.vfs_lookup.game"));
}
