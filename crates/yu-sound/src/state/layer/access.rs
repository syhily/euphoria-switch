use crate::state::Fade;
use crate::state::PlayState;
use crate::state::layer::FileType;
use crate::state::layer::Layer;
use crate::stream::Stream;

impl Layer {
    pub fn new() -> Self {
        Self {
            container: false,
            file_arg: Vec::new(),
            resolved: Vec::new(),
            meta: None,
            enabled: true,
            state: PlayState::Stopped,
            paused: false,
            loop_setting: 0,
            loop_count: 0,
            start_ms: 0,
            restart_ms: 0,
            end_ms: 0,
            pan: 256,
            pitch: 256,
            volume_current: 256,
            volume_target: 256,
            stream: None,
            pending_seek_ms: None,
            position_ms: 0,
            playhead_ms: 0.0,
            total_ms: 0,
            fade: Fade::none(),
            delay_ms: 0.0,
        }
    }

    pub(crate) fn container() -> Self {
        let mut layer = Self::new();
        layer.container = true;
        layer
    }

    pub(crate) fn is_container(&self) -> bool {
        self.container
    }

    pub fn file_type(&self) -> FileType {
        self.meta.as_ref().map_or(FileType::None, |m| m.file_type)
    }

    pub fn state(&self) -> PlayState {
        self.state
    }

    pub fn loop_count(&self) -> i64 {
        self.loop_count
    }

    pub fn position_ms(&self) -> i64 {
        self.position_ms
    }

    pub(crate) fn playhead_ms(&self) -> f64 {
        self.playhead_ms
    }

    pub(crate) fn set_position(&mut self, ms: i64) {
        self.position_ms = ms;
        self.playhead_ms = ms as f64;
        self.pending_seek_ms = Some(ms);
    }

    pub fn total_ms(&self) -> i64 {
        self.total_ms
    }

    pub fn loop_setting(&self) -> i64 {
        self.loop_setting
    }

    pub(crate) fn deliver_pending_seek(&mut self, stream: &mut Stream) {
        if let Some(ms) = self.pending_seek_ms.take() {
            stream.request_seek_ms(ms);
        }
    }

    pub(crate) fn has_stream(&self) -> bool {
        self.stream.is_some()
    }

    pub(crate) fn paused(&self) -> bool {
        self.paused
    }

    pub(crate) fn pan(&self) -> i64 {
        self.pan
    }

    pub(crate) fn pitch(&self) -> i64 {
        self.pitch
    }

    pub(crate) fn end_ms(&self) -> i64 {
        self.end_ms
    }

    pub(crate) fn delay_ms(&self) -> f64 {
        self.delay_ms
    }
}

impl Default for Layer {
    fn default() -> Self {
        Self::new()
    }
}
