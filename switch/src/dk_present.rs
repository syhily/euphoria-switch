pub mod dksh;
pub mod geometry;
pub mod vectors;
#[cfg(target_os = "horizon")]
mod window;

#[cfg(target_os = "horizon")]
pub(crate) use window::create_surface;
#[cfg(target_os = "horizon")]
pub use window::window_size;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorKind {
    Arrow,
    Hand,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorArgs {
    pub kind: CursorKind,
    pub x: f32,
    pub y: f32,
}
