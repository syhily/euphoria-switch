#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HidTouchState {
    pub delta_time: u64,
    pub attributes: u32,
    pub finger_id: u32,
    pub x: u32,
    pub y: u32,
    pub diameter_x: u32,
    pub diameter_y: u32,
    pub rotation_angle: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HidTouchScreenState {
    pub sampling_number: u64,
    pub count: i32,
    pub reserved: u32,
    pub touches: [HidTouchState; 16],
}

const _: () = assert!(core::mem::size_of::<HidTouchState>() == 40);
const _: () = assert!(core::mem::offset_of!(HidTouchState, x) == 16);
const _: () = assert!(core::mem::size_of::<HidTouchScreenState>() == 656);

pub trait TouchIo {
    fn read(&self) -> HidTouchScreenState;
}

pub fn extract_first_touch(state: &HidTouchScreenState) -> Option<(f32, f32)> {
    if state.count <= 0 {
        return None;
    }
    let touch = &state.touches[0];
    Some((touch.x as f32, touch.y as f32))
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
        self.io.as_ref().and_then(|io| extract_first_touch(&io.read()))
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
        #[link(name = "nx")]
        unsafe extern "C" {
            fn hidInitializeTouchScreen();
        }
        // SAFETY: activates libnx touchscreen sampling; safe after hidInitialize in __appInit.
        unsafe { hidInitializeTouchScreen() };
    }
}

#[cfg(target_os = "horizon")]
impl TouchIo for LibnxTouchIo {
    fn read(&self) -> HidTouchScreenState {
        #[link(name = "nx")]
        unsafe extern "C" {
            fn hidGetTouchScreenStates(states: *mut HidTouchScreenState, count: usize) -> usize;
        }
        let mut state = HidTouchScreenState::default();
        // SAFETY: state is valid stack storage for a single HidTouchScreenState entry.
        unsafe { hidGetTouchScreenStates(&mut state, 1) };
        state
    }
}
