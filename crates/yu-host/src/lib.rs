pub mod create;
pub mod cursor;
pub mod cursor_sync;
pub mod emergency;
pub mod input;
pub mod pointer;
pub mod viewport;

pub use create::EngineFactoryConfig;
pub use create::create_engine;
pub use create::create_engine_at;
pub use create::create_engine_configured;
pub use create::create_engine_with_gpu;
pub use create::create_engine_with_gpu_and_patch;
pub use emergency::enable_emergency_escape;

pub const CURSOR_SRC_W: u32 = 46;
pub const CURSOR_SRC_H: u32 = 48;
pub const ARROW_BASE_HEIGHT: f32 = 26.0;
pub const HAND_BASE_HEIGHT: f32 = 30.0;
pub const ARROW_HOTSPOT_X: f32 = 4.0;
pub const ARROW_HOTSPOT_Y: f32 = 4.0;
pub const HAND_HOTSPOT_X: f32 = 9.0;
pub const HAND_HOTSPOT_Y: f32 = 9.0;
pub const ARROW_SRC_W: u32 = 46;
pub const ARROW_SRC_H: u32 = 48;
pub const HAND_SRC_W: u32 = 64;
pub const HAND_SRC_H: u32 = 64;

pub fn config_visible(engine: &yu_engine::engine::Engine) -> bool {
    engine.last_frame().is_some_and(|frame| {
        frame.layers.iter().any(|layer| {
            layer.visible
                && layer
                    .id
                    .as_bytes()
                    .windows(b"ES.CONFIG.".len())
                    .any(|part| part == b"ES.CONFIG.")
        })
    })
}
