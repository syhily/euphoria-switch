use euphoria_switch::deko3d::inline::dkMakeImageHandle;
use euphoria_switch::deko3d::inline::dkMakeSamplerHandle;
use euphoria_switch::deko3d::inline::dkMakeTextureHandle;

#[test]
fn image_handles_keep_the_low_twenty_bits() {
    assert_eq!(unsafe { dkMakeImageHandle(0xffff_ffff) }, 0x000f_ffff);
    assert_eq!(unsafe { dkMakeImageHandle(0x1234_5678) }, 0x0004_5678);
    assert_eq!(unsafe { dkMakeImageHandle(0) }, 0);
}

#[test]
fn sampler_handles_occupy_the_top_twelve_bits() {
    assert_eq!(unsafe { dkMakeSamplerHandle(0xfff) }, 0xfff0_0000);
    assert_eq!(unsafe { dkMakeSamplerHandle(0x1fff) }, 0xfff0_0000);
    assert_eq!(unsafe { dkMakeSamplerHandle(0) }, 0);
}

#[test]
fn texture_handles_combine_image_and_sampler() {
    assert_eq!(unsafe { dkMakeTextureHandle(0xabcdef, 0x123) }, 0x123b_cdef);
    assert_eq!(unsafe { dkMakeTextureHandle(0, 0) }, 0);
}
