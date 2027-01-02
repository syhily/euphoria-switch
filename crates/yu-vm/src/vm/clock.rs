use yu_model::clock::HostLocalTime;

use crate::vm::HostClock;
use crate::vm::take_skip_flag;

pub struct Clock {
    pub(crate) frame: u64,

    pub(crate) now_ms: u32,

    pub(crate) live_clock: Option<HostClock>,

    pub(crate) start_ms: u32,

    pub(crate) local_time: Option<HostLocalTime>,

    pub(crate) frame_ms: u32,

    pub(crate) fps: u32,

    pub(crate) skip: bool,

    pub(crate) fps_skip: bool,
}

impl Clock {
    pub fn fps(&self) -> u32 {
        self.fps
    }
    pub fn skip(&self) -> bool {
        self.skip
    }
    pub fn fps_skip(&self) -> bool {
        self.fps_skip
    }
    pub fn take_skip(&mut self) -> bool {
        take_skip_flag(&mut self.skip)
    }
    pub fn now_ms(&self) -> u32 {
        self.live_clock.map_or(self.now_ms, |clock| clock.now_ms())
    }
    pub(crate) fn logical_now_ms(&self) -> u32 {
        self.now_ms
    }
    pub fn set_live_clock(&mut self, clock: Option<HostClock>) {
        self.live_clock = clock;
    }
    pub(crate) fn start_ms(&self) -> u32 {
        self.start_ms
    }
    pub(crate) fn local_time(&self) -> Option<HostLocalTime> {
        self.local_time
    }
    pub fn set_fps(&mut self, fps: u32, skip: bool) {
        self.fps = fps;
        self.skip = skip;
        self.fps_skip = skip;
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
}
