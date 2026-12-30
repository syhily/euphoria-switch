use std::mem::size_of;

pub const RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
pub const DEVICE_FRAMES: usize = 1024;
pub const TARGET_QUEUE_MS: u32 = 50;
pub const TARGET_FRAMES: usize = (RATE as usize) * (TARGET_QUEUE_MS as usize) / 1000;
pub const MIX_QUANTUM_FRAMES: usize = (RATE as usize) / 100;

pub const BYTES_PER_FRAME: usize = CHANNELS * size_of::<i16>();

#[derive(Default)]
pub struct PumpTracker {
    last_state_id: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PumpAction {
    pub clear: bool,
    pub render_frames: usize,
}

pub fn queued_frames(queued_bytes: usize) -> usize {
    queued_bytes / BYTES_PER_FRAME
}

pub fn device_latency_ms(queued_bytes: usize) -> u32 {
    let frames = queued_frames(queued_bytes).saturating_add(DEVICE_FRAMES * 2);
    u32::try_from(frames.saturating_mul(1000) / (RATE as usize)).unwrap_or(u32::MAX)
}

impl PumpTracker {
    pub fn reset(&mut self) {
        self.last_state_id = usize::MAX;
    }

    pub fn plan(&mut self, state_id: usize, active: bool, queued_bytes: usize) -> PumpAction {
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
