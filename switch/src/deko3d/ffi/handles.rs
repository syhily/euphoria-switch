#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

pub type DkResHandle = u32;

#[inline]
pub const fn make_image_handle(id: u32) -> DkResHandle {
    id & ((1u32 << 20) - 1)
}

#[inline]
pub const fn make_texture_handle(image_id: u32, sampler_id: u32) -> DkResHandle {
    make_image_handle(image_id) | (sampler_id << 20)
}

pub enum DkDeviceHandle {}

pub enum DkMemBlockHandle {}

pub enum DkCmdBufHandle {}

pub enum DkQueueHandle {}

pub enum DkSwapchainHandle {}

#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct DkFence {
    _storage: [u8; 64],
}

impl Default for DkFence {
    fn default() -> Self {
        Self { _storage: [0; 64] }
    }
}

#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct DkShader {
    _storage: [u8; 128],
}

impl Default for DkShader {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct DkImageLayout {
    _storage: [u8; 128],
}

impl Default for DkImageLayout {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct DkImage {
    _storage: [u8; 128],
}

impl Default for DkImage {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(4))]
#[derive(Debug, Copy, Clone, Default)]
pub struct DkImageDescriptor {
    _storage: [u8; 32],
}

#[repr(C, align(4))]
#[derive(Debug, Copy, Clone, Default)]
pub struct DkSamplerDescriptor {
    _storage: [u8; 32],
}
