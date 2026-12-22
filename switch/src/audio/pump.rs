use std::mem::size_of;

pub(super) const RATE: u32 = 48_000;
pub(super) const CHANNELS: usize = 2;
pub(super) const DEVICE_FRAMES: usize = 1024;
pub(super) const TARGET_QUEUE_MS: u32 = 50;
pub(super) const TARGET_FRAMES: usize = (RATE as usize) * (TARGET_QUEUE_MS as usize) / 1000;

const BYTES_PER_FRAME: usize = CHANNELS * size_of::<i16>();

#[derive(Default)]
pub(super) struct PumpTracker {
    last_state_id: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PumpAction {
    pub clear: bool,
    pub render_frames: usize,
}

pub(super) fn queued_frames(queued_bytes: usize) -> usize {
    queued_bytes / BYTES_PER_FRAME
}

pub(super) fn device_latency_ms(queued_bytes: usize) -> u32 {
    let frames = queued_frames(queued_bytes).saturating_add(DEVICE_FRAMES * 2);
    (frames.saturating_mul(1000) / (RATE as usize)) as u32
}

impl PumpTracker {
    pub(super) fn reset(&mut self) {
        self.last_state_id = usize::MAX;
    }

    pub(super) fn plan(&mut self, state_id: usize, active: bool, queued_bytes: usize) -> PumpAction {
        let switched_engine = self.last_state_id != 0 && self.last_state_id != state_id;
        self.last_state_id = state_id;

        if !active {
            return PumpAction {
                clear: switched_engine,
                render_frames: 0,
            };
        }

        if switched_engine {
            return PumpAction {
                clear: true,
                render_frames: TARGET_FRAMES,
            };
        }

        let deficit = TARGET_FRAMES.saturating_sub(queued_frames(queued_bytes));
        PumpAction {
            clear: false,
            render_frames: deficit,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::CHANNELS;
    use super::PumpTracker;
    use super::TARGET_FRAMES;
    use super::device_latency_ms;
    use super::queued_frames;

    fn bytes(frames: usize) -> usize {
        frames * CHANNELS * std::mem::size_of::<i16>()
    }

    #[test]
    fn queued_frames_converts_bytes_to_frames() {
        assert_eq!(queued_frames(0), 0);
        assert_eq!(queued_frames(bytes(4800)), 4800);
        assert_eq!(TARGET_FRAMES, 2400);
    }

    #[test]
    fn idle_does_not_queue_silence_and_preserves_stream_tail() {
        let mut tracker = PumpTracker::default();
        let idle = tracker.plan(1, false, bytes(2000));
        assert!(!idle.clear);
        assert_eq!(idle.render_frames, 0);

        let still_idle = tracker.plan(1, false, 0);
        assert!(!still_idle.clear);
        assert_eq!(still_idle.render_frames, 0);
    }

    #[test]
    fn active_audio_tops_up_to_low_target_without_dropping_queue() {
        let mut tracker = PumpTracker::default();
        let first = tracker.plan(1, true, 0);
        assert!(!first.clear);
        assert_eq!(first.render_frames, TARGET_FRAMES);

        let top_up = tracker.plan(1, true, bytes(TARGET_FRAMES - 480));
        assert!(!top_up.clear);
        assert_eq!(top_up.render_frames, 480);

        let full = tracker.plan(1, true, bytes(TARGET_FRAMES + 960));
        assert!(!full.clear);
        assert_eq!(full.render_frames, 0);
    }

    #[test]
    fn engine_switch_clears_old_audio_and_restarts_immediately() {
        let mut tracker = PumpTracker::default();
        tracker.plan(10, true, bytes(100));
        let next_engine = tracker.plan(20, true, bytes(2000));
        assert!(next_engine.clear);
        assert_eq!(next_engine.render_frames, TARGET_FRAMES);

        tracker.plan(20, false, bytes(2000));
        tracker.reset();
        let after_reset = tracker.plan(20, true, bytes(1000));
        assert!(after_reset.clear);
        assert_eq!(after_reset.render_frames, TARGET_FRAMES);
    }

    #[test]
    fn latency_ms_matches_actual_queued_frames_plus_device_buffers() {
        assert_eq!(device_latency_ms(0), 42);
        assert_eq!(device_latency_ms(bytes(TARGET_FRAMES)), 92);
        assert_eq!(device_latency_ms(bytes(2400)), 92);
    }
}
