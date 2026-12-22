use euphoria_windows::audio::BUFFER_MS;
use euphoria_windows::audio::FRAMES_PER_BUFFER;
use euphoria_windows::audio::TARGET_QUEUED_MS;
use euphoria_windows::audio::queued_latency_ms;

#[test]
fn latency_tracks_queued_buffers() {
    assert_eq!(queued_latency_ms(0), 0);
    assert_eq!(queued_latency_ms(5), 100);
    assert!(queued_latency_ms(4) <= TARGET_QUEUED_MS);
    assert_eq!(FRAMES_PER_BUFFER * BUFFER_MS as usize, 960 * 20);
}
