use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use yu_host::audio::AudioInner;
use yu_host::audio::Slot;

#[test]
fn drop_stops_and_joins_the_mixer_thread() {
    let running = Arc::new(AtomicBool::new(true));
    let thread_running = Arc::clone(&running);
    let (finished_tx, finished_rx) = std::sync::mpsc::channel();
    let mixer = std::thread::spawn(move || {
        while thread_running.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
        finished_tx.send(()).unwrap();
    });
    let inner = AudioInner {
        slot: Slot::default(),
        latency_ms: Arc::default(),
        running,
        mixer: Mutex::new(Some(mixer)),
    };

    drop(inner);

    assert!(finished_rx.try_recv().is_ok(), "Drop must wait for the mixer to exit");
}
