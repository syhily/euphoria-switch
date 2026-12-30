pub mod button;
pub mod create;
pub mod cursor;
pub mod cursor_sync;
pub mod dialog;
pub mod emergency;
pub mod input;
pub mod pointer;
pub mod tray;
pub mod viewport;
pub mod window_sync;

pub use create::EngineFactoryConfig;
pub use create::create_engine;
pub use create::create_engine_configured;
pub use create::create_engine_with_project;
pub use emergency::EmergencyEscape;
pub use tray::config_visible;

pub const ARROW_SRC_W: u32 = 46;
pub const ARROW_SRC_H: u32 = 48;
pub const ARROW_HOTSPOT_X: f32 = 4.0;
pub const ARROW_HOTSPOT_Y: f32 = 4.0;
pub const HAND_SRC_W: u32 = 64;
pub const HAND_SRC_H: u32 = 64;
pub const HAND_HOTSPOT_X: f32 = 9.0;
pub const HAND_HOTSPOT_Y: f32 = 9.0;
