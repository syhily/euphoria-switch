use std::rc::Rc;

use yu_gfx::Pixels;
use yu_gfx::SizeU32;
use yu_gfx::surface::FrozenAsset;
use yu_gfx::surface::FrozenSurface;
use yu_gfx::surface::Texture;
use yu_gfx::surface::scale;
use yu_gfx::surface::scale::ScaleProfile;

#[test]
fn size4_identity_copies_the_source_pixels() {
    let size = SizeU32 { width: 5, height: 4 };
    let pixels = Pixels::new(Texture {
        width: size.width,
        height: size.height,
        rgba: (0..80).map(|i| (i * 7) as u8).collect(),
    });
    let surface =
        FrozenSurface::Asset(FrozenAsset::from_pixels(Rc::from(b"img/a.png".as_slice()), pixels.share()).unwrap());
    let full = [0, 0, 4, 3];
    let rect = full.map(i64::from);
    let identity = surface
        .clone()
        .size4(size, Some(full), ScaleProfile::default())
        .unwrap();
    assert_eq!(identity.to_texture().rgba, pixels.get().rgba);
    assert_eq!(
        identity.to_texture().rgba,
        scale::size4(pixels.get(), size, rect, ScaleProfile::default()).unwrap()
    );
    let half = SizeU32 { width: 2, height: 2 };
    let resampled = surface.size4(half, Some(full), ScaleProfile::default()).unwrap();
    assert_eq!(
        resampled.to_texture().rgba,
        scale::size4(pixels.get(), half, rect, ScaleProfile::default()).unwrap()
    );
    assert_ne!(resampled.to_texture().rgba, pixels.get().rgba);
}
