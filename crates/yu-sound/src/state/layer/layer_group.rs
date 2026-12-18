use super::*;

#[derive(Debug)]
pub struct Layer {
    pub(crate) container: bool,

    pub(crate) file_arg: Vec<u8>,

    pub(crate) resolved: Vec<u8>,

    pub(crate) meta: Option<SoundMeta>,
    pub(crate) enabled: bool,
    pub(crate) state: PlayState,
    pub(crate) paused: bool,
    pub(crate) loop_setting: i64,
    pub(crate) loop_count: i64,
    pub(crate) fade_ms: i64,
    pub(crate) start_ms: i64,
    pub(crate) restart_ms: i64,
    pub(crate) end_ms: i64,
    pub(crate) pan: i64,
    pub(crate) pitch: i64,

    pub(crate) volume_current: i64,

    pub(crate) volume_target: i64,

    pub stream: RefCell<Option<Box<Stream>>>,
    pub(crate) position_ms: i64,

    pub(crate) playhead_ms: f64,
    pub(crate) total_ms: i64,
    pub(crate) fade: Fade,

    pub(crate) delay_ms: f64,
}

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
            fade_ms: 0,
            start_ms: 0,
            restart_ms: 0,
            end_ms: 0,

            pan: 256,
            pitch: 256,
            volume_current: 256,
            volume_target: 256,
            stream: RefCell::new(None),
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

    pub fn is_container(&self) -> bool {
        self.container
    }

    pub fn file_type(&self) -> FileType {
        self.meta
            .as_ref()
            .map(|m| m.file_type)
            .unwrap_or(FileType::None)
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

        if let Some(stream) = self.stream.get_mut() {
            stream.request_seek_ms(ms);
        }
    }

    pub fn total_ms(&self) -> i64 {
        self.total_ms
    }

    pub fn loop_setting(&self) -> i64 {
        self.loop_setting
    }

    pub(crate) fn stream_mut(&self) -> RefMut<'_, Option<Box<Stream>>> {
        self.stream.borrow_mut()
    }

    pub(crate) fn has_stream(&self) -> bool {
        self.stream.borrow().is_some()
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

    pub(crate) fn restart_ms(&self) -> i64 {
        self.restart_ms
    }

    pub(crate) fn delay_ms(&self) -> f64 {
        self.delay_ms
    }

    pub fn audible_volume(&self) -> i64 {
        if self.enabled {
            self.volume_current.clamp(0, 256)
        } else {
            0
        }
    }
}
