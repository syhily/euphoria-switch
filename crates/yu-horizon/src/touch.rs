#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HidTouchState {
    delta_time: u64,
    attributes: u32,
    finger_id: u32,
    x: u32,
    y: u32,
    diameter_x: u32,
    diameter_y: u32,
    rotation_angle: u32,
    reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HidTouchScreenState {
    sampling_number: u64,
    count: i32,
    reserved: u32,
    touches: [HidTouchState; 16],
}

const _: () = assert!(core::mem::size_of::<HidTouchState>() == 40);
const _: () = assert!(core::mem::offset_of!(HidTouchState, x) == 16);
const _: () = assert!(core::mem::size_of::<HidTouchScreenState>() == 656);

#[link(name = "nx")]
unsafe extern "C" {
    fn hidInitializeTouchScreen();
    fn hidGetTouchScreenStates(states: *mut HidTouchScreenState, count: usize) -> usize;
}

pub(crate) struct TouchScreen;

impl Default for TouchScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl TouchScreen {
    pub(crate) fn new() -> Self {
        unsafe {
            // SAFETY: activates libnx touchscreen sampling; safe to call after hidInitialize in __appInit.
            hidInitializeTouchScreen();
        }
        Self
    }

    pub(crate) fn poll(&self) -> Option<(f32, f32)> {
        let mut state = HidTouchScreenState::default();
        let count = unsafe {
            // SAFETY: state is valid stack storage for a single HidTouchScreenState entry.
            hidGetTouchScreenStates(&mut state, 1)
        };
        if count == 0 || state.count <= 0 {
            return None;
        }
        let touch = state.touches[0];
        Some((touch.x as f32, touch.y as f32))
    }
}
