pub use yu_nx::bindings::HidTouchScreenState;

pub trait TouchIo {
    fn read(&self) -> HidTouchScreenState;
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TouchSample {
    pub first: Option<(f32, f32)>,
    pub second: Option<(f32, f32)>,
}

pub fn extract_first_touch(state: &HidTouchScreenState) -> Option<(f32, f32)> {
    if state.count <= 0 {
        return None;
    }
    let touch = &state.touches[0];
    Some((touch.x as f32, touch.y as f32))
}

pub fn extract_touch_sample(state: &HidTouchScreenState) -> TouchSample {
    let Some(first) = extract_first_touch(state) else {
        return TouchSample::default();
    };
    TouchSample {
        first: Some(first),
        second: (state.count >= 2).then(|| {
            let touch = &state.touches[1];
            (touch.x as f32, touch.y as f32)
        }),
    }
}

#[derive(Default)]
pub struct TouchScreen {
    io: Option<Box<dyn TouchIo>>,
}

impl TouchScreen {
    pub fn with_io(io: Box<dyn TouchIo>) -> Self {
        Self { io: Some(io) }
    }

    pub fn poll(&self) -> Option<(f32, f32)> {
        self.poll_sample().first
    }

    pub fn poll_sample(&self) -> TouchSample {
        self.io
            .as_ref()
            .map_or_else(TouchSample::default, |io| extract_touch_sample(&io.read()))
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn new() -> Self {
        LibnxTouchIo::initialize();
        Self {
            io: Some(Box::new(LibnxTouchIo)),
        }
    }
}

#[cfg(target_os = "horizon")]
struct LibnxTouchIo;

#[cfg(target_os = "horizon")]
impl LibnxTouchIo {
    fn initialize() {
        // SAFETY: activates libnx touchscreen sampling; safe after hidInitialize in __appInit.
        unsafe { yu_nx::bindings::hidInitializeTouchScreen() };
    }
}

#[cfg(target_os = "horizon")]
impl TouchIo for LibnxTouchIo {
    fn read(&self) -> HidTouchScreenState {
        let mut state = HidTouchScreenState::default();
        // SAFETY: state is valid stack storage for a single HidTouchScreenState entry.
        unsafe { yu_nx::bindings::hidGetTouchScreenStates(&mut state, 1) };
        state
    }
}
