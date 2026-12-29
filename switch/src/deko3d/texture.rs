use std::boxed::Box;
use std::sync::Arc;

use wgpu_types as wgt;

use crate::deko3d::ffi::DkImage;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::shared::Shared;

#[derive(Debug)]
pub struct Texture {
    pub(crate) image: Box<DkImage>,
    pub(crate) mem_block: Option<DkMemBlock>,
    pub(crate) _shared: Option<Arc<Shared>>,
    pub(crate) format: wgt::TextureFormat,
    pub(crate) samples: u32,
    pub(crate) is_3d: bool,
    pub(crate) layers: u32,
    pub(crate) slot: Option<i32>,
}

impl Texture {
    pub(crate) fn is_3d(&self) -> bool {
        self.is_3d
    }
}

// SAFETY: deko3d image handles are device-scoped and wgpu-hal retains their backing block.
unsafe impl Send for Texture {}
// SAFETY: Initialized image metadata is immutable and GPU access is ordered by the queue.
unsafe impl Sync for Texture {}

#[derive(Debug)]
pub struct TextureView {
    pub(crate) view: DkImageView,
    pub(crate) descriptor: Option<u32>,
    pub(crate) storage_descriptor: Option<u32>,
    pub(crate) format: wgt::TextureFormat,
}

// SAFETY: wgpu-hal keeps the source image alive until its last view is destroyed.
unsafe impl Send for TextureView {}
// SAFETY: A deko3d image view refers to immutable image metadata for the lifetime of the view.
unsafe impl Sync for TextureView {}
