use std::mem::offset_of;
use std::mem::size_of;

use euphoria_switch::deko3d::ffi::DkCmdBufMaker;
use euphoria_switch::deko3d::ffi::DkCompareOp;
use euphoria_switch::deko3d::ffi::DkDevice;
use euphoria_switch::deko3d::ffi::DkDeviceMaker;
use euphoria_switch::deko3d::ffi::DkDsSource;
use euphoria_switch::deko3d::ffi::DkFilter;
use euphoria_switch::deko3d::ffi::DkImage;
use euphoria_switch::deko3d::ffi::DkImageFormat;
use euphoria_switch::deko3d::ffi::DkImageLayoutMaker;
use euphoria_switch::deko3d::ffi::DkImageSwizzle;
use euphoria_switch::deko3d::ffi::DkImageType;
use euphoria_switch::deko3d::ffi::DkImageView;
use euphoria_switch::deko3d::ffi::DkMemBlock;
use euphoria_switch::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use euphoria_switch::deko3d::ffi::DkMemBlockFlags_GpuCached;
use euphoria_switch::deko3d::ffi::DkMemBlockMaker;
use euphoria_switch::deko3d::ffi::DkMipFilter;
use euphoria_switch::deko3d::ffi::DkMsMode;
use euphoria_switch::deko3d::ffi::DkQueueFlags_Compute;
use euphoria_switch::deko3d::ffi::DkQueueFlags_EnableZcull;
use euphoria_switch::deko3d::ffi::DkQueueFlags_Graphics;
use euphoria_switch::deko3d::ffi::DkQueueFlags_MediumPrio;
use euphoria_switch::deko3d::ffi::DkQueueMaker;
use euphoria_switch::deko3d::ffi::DkSampler;
use euphoria_switch::deko3d::ffi::DkSamplerReduction;
use euphoria_switch::deko3d::ffi::DkShaderMaker;
use euphoria_switch::deko3d::ffi::DkSwapchainMaker;
use euphoria_switch::deko3d::ffi::DkTileSize;
use euphoria_switch::deko3d::ffi::DkWrapMode;
use euphoria_switch::deko3d::inline::dkCmdBufMakerDefaults;
use euphoria_switch::deko3d::inline::dkDeviceMakerDefaults;
use euphoria_switch::deko3d::inline::dkImageLayoutMakerDefaults;
use euphoria_switch::deko3d::inline::dkImageViewDefaults;
use euphoria_switch::deko3d::inline::dkMemBlockMakerDefaults;
use euphoria_switch::deko3d::inline::dkQueueMakerDefaults;
use euphoria_switch::deko3d::inline::dkSamplerDefaults;
use euphoria_switch::deko3d::inline::dkShaderMakerDefaults;
use euphoria_switch::deko3d::inline::dkSwapchainMakerDefaults;

const ONES: u8 = 0xff;

fn applied<T>(fill: u8, apply: impl FnOnce(*mut T)) -> Box<[u8]> {
    let mut bytes = vec![fill; size_of::<T>()].into_boxed_slice();
    apply(bytes.as_mut_ptr().cast());
    bytes
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn untouched(bytes: &[u8], range: std::ops::Range<usize>) -> bool {
    bytes[range].iter().all(|byte| *byte == ONES)
}

struct Slot<T>(*mut T);

impl<T> Slot<T> {
    fn new() -> Self {
        let pointer = unsafe { std::alloc::alloc(std::alloc::Layout::new::<T>()) };
        assert!(!pointer.is_null());
        Self(pointer.cast())
    }

    fn as_ptr(&self) -> *mut T {
        self.0
    }
}

impl<T> std::ops::Deref for Slot<T> {
    type Target = T;

    fn deref(&self) -> &T {
        unsafe { &*self.0 }
    }
}

impl<T> Drop for Slot<T> {
    fn drop(&mut self) {
        unsafe { std::alloc::dealloc(self.0.cast(), std::alloc::Layout::new::<T>()) };
    }
}

#[test]
fn device_maker_defaults_clear_the_callbacks() {
    let bytes = applied::<DkDeviceMaker>(ONES, |maker| unsafe { dkDeviceMakerDefaults(maker) });
    assert!(bytes[..36].iter().all(|byte| *byte == 0));
    assert!(untouched(&bytes, 36..40), "the tail padding is not part of the struct");
}

#[test]
fn mem_block_maker_defaults_are_cpu_uncached_and_gpu_cached() {
    let device = 0x1122_3344_5566_7788usize as DkDevice;
    let maker = &mut unsafe { core::mem::zeroed::<DkMemBlockMaker>() };
    unsafe { dkMemBlockMakerDefaults(maker, device, 0x10000) };
    assert_eq!(maker.device as usize, device as usize);
    assert_eq!(maker.size, 0x10000);
    assert_eq!(maker.flags, DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached);
    assert!(maker.storage.is_null());
}

#[test]
fn cmdbuf_maker_defaults_clear_the_callback() {
    let bytes = applied::<DkCmdBufMaker>(ONES, |maker| unsafe {
        dkCmdBufMakerDefaults(maker, core::ptr::null_mut())
    });
    assert!(bytes.iter().all(|byte| *byte == 0));
}

#[test]
fn queue_maker_defaults_match_the_header_limits() {
    let maker = &mut unsafe { core::mem::zeroed::<DkQueueMaker>() };
    unsafe { dkQueueMakerDefaults(maker, core::ptr::null_mut()) };
    assert_eq!(
        maker.flags,
        DkQueueFlags_Graphics | DkQueueFlags_Compute | DkQueueFlags_MediumPrio | DkQueueFlags_EnableZcull
    );
    assert_eq!(maker.commandMemorySize, 0x1_0000);
    assert_eq!(maker.flushThreshold, 0x2000);
    assert_eq!(maker.perWarpScratchMemorySize, 0x800);
    assert_eq!(maker.maxConcurrentComputeJobs, 128);

    let bytes = applied::<DkQueueMaker>(ONES, |maker| unsafe {
        dkQueueMakerDefaults(maker, core::ptr::null_mut())
    });
    assert!(untouched(&bytes, 28..32), "the tail padding is not part of the struct");
}

#[test]
fn shader_maker_defaults_zero_control_and_program_id() {
    let code_mem = 0x8877_6655_4433_2211usize as DkMemBlock;
    let maker = &mut unsafe { core::mem::zeroed::<DkShaderMaker>() };
    unsafe { dkShaderMakerDefaults(maker, code_mem, 0x400) };
    assert_eq!(maker.codeMem as usize, code_mem as usize);
    assert!(maker.control.is_null());
    assert_eq!(maker.codeOffset, 0x400);
    assert_eq!(maker.programId, 0);
}

#[test]
fn image_layout_maker_defaults_describe_an_empty_2d_image() {
    let maker = &mut unsafe { core::mem::zeroed::<DkImageLayoutMaker>() };
    unsafe { dkImageLayoutMakerDefaults(maker, core::ptr::null_mut()) };
    assert_eq!(maker.type_, DkImageType::DkImageType_2D);
    assert_eq!(maker.flags, 0);
    assert_eq!(maker.format, DkImageFormat::DkImageFormat_None);
    assert_eq!(maker.msMode, DkMsMode::DkMsMode_1x);
    assert_eq!(maker.dimensions, [0; 3]);
    assert_eq!(maker.mipLevels, 1);
    assert_eq!(
        unsafe { maker.__bindgen_anon_1.tileSize },
        DkTileSize::DkTileSize_OneGob
    );
}

#[test]
fn image_view_defaults_use_the_identity_swizzle() {
    let image = 0xaabb_ccdd_eeff_0011usize as *const DkImage;
    let view = &mut unsafe { core::mem::zeroed::<DkImageView>() };
    unsafe { dkImageViewDefaults(view, image) };
    assert_eq!(view.pImage as usize, image as usize);
    assert_eq!(view.type_, DkImageType::DkImageType_None);
    assert_eq!(view.format, DkImageFormat::DkImageFormat_None);
    assert_eq!(
        view.swizzle,
        [
            DkImageSwizzle::DkImageSwizzle_Red,
            DkImageSwizzle::DkImageSwizzle_Green,
            DkImageSwizzle::DkImageSwizzle_Blue,
            DkImageSwizzle::DkImageSwizzle_Alpha,
        ]
    );
    assert_eq!(view.dsSource, DkDsSource::DkDsSource_Depth);
    assert_eq!((view.layerOffset, view.layerCount), (0, 0));
    assert_eq!((view.mipLevelOffset, view.mipLevelCount), (0, 0));
}

#[test]
fn sampler_defaults_sample_nearest_with_repeat_wrapping() {
    let sampler = Slot::<DkSampler>::new();
    unsafe { dkSamplerDefaults(sampler.as_ptr()) };
    assert_eq!(sampler.minFilter, DkFilter::DkFilter_Nearest);
    assert_eq!(sampler.magFilter, DkFilter::DkFilter_Nearest);
    assert_eq!(sampler.mipFilter, DkMipFilter::DkMipFilter_None);
    assert_eq!(sampler.wrapMode, [DkWrapMode::DkWrapMode_Repeat; 3]);
    assert_eq!((sampler.lodClampMin, sampler.lodClampMax), (0.0, 1000.0));
    assert_eq!((sampler.lodBias, sampler.lodSnap), (0.0, 0.0));
    assert!(!sampler.compareEnable);
    assert_eq!(sampler.compareOp, DkCompareOp::DkCompareOp_Less);
    assert!(sampler.borderColor.iter().all(|color| unsafe { color.value_ui } == 0));
    assert_eq!(sampler.maxAnisotropy, 1.0);
    assert_eq!(
        sampler.reductionMode,
        DkSamplerReduction::DkSamplerReduction_WeightedAverage
    );

    let bytes = applied::<DkSampler>(ONES, |sampler| unsafe { dkSamplerDefaults(sampler) });
    let hole = offset_of!(DkSampler, compareOp) - 3..offset_of!(DkSampler, compareOp);
    assert!(untouched(&bytes, hole), "the alignment hole is not part of the struct");
}

#[test]
fn swapchain_maker_defaults_copy_the_image_list() {
    let images = [core::ptr::null::<DkImage>(); 2];
    let window = 0x0011_2233_4455_6677usize as *mut core::ffi::c_void;
    let maker = &mut unsafe { core::mem::zeroed::<DkSwapchainMaker>() };
    unsafe { dkSwapchainMakerDefaults(maker, core::ptr::null_mut(), window, images.as_ptr(), 2) };
    assert!(maker.device.is_null());
    assert_eq!(maker.nativeWindow as usize, window as usize);
    assert_eq!(maker.pImages, images.as_ptr());
    assert_eq!(maker.numImages, 2);

    let bytes = applied::<DkSwapchainMaker>(ONES, |maker| unsafe {
        dkSwapchainMakerDefaults(
            maker,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null(),
            2,
        )
    });
    assert_eq!(word(&bytes, 24), 2);
    assert!(untouched(&bytes, 28..32), "the tail padding is not part of the struct");
}
