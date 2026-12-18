use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yu_host_switch::audio::{AudioInner, Slot};
use yu_host_switch::audio_ring::SpscRing;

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
        device: 0,
        slot: Slot::default(),
        ring: Arc::new(SpscRing::new(64)),
        running,
        mixer: Mutex::new(Some(mixer)),
    };

    drop(inner);

    assert!(
        finished_rx.try_recv().is_ok(),
        "Drop must wait for the mixer to exit"
    );
}

#[export_name = "yu_sdl_audio_close"]
extern "C" fn audio_close_stub(_device: u32) {}
