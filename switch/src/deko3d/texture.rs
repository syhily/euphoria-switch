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

unsafe impl Send for Texture {}
unsafe impl Sync for Texture {}

#[derive(Debug)]
pub struct TextureView {
    pub(crate) view: DkImageView,

    pub(crate) descriptor: Option<u32>,
    pub(crate) format: wgt::TextureFormat,
}

unsafe impl Send for TextureView {}
unsafe impl Sync for TextureView {}
