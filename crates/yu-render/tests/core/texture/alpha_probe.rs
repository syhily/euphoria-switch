use yu_gfx::ImageFormat;

use crate::texture::fixtures::png_rgb_solid;
use crate::texture::fixtures::png_solid;
use crate::texture::fixtures::store;

fn alpha_store() -> yu_render::core::texture::TextureStore {
    store(
        &[
            (b"img/rgba.png", png_solid([1, 2, 3, 255])),
            (b"img/rgb.png", png_rgb_solid([4, 5, 6])),
        ],
        vec![ImageFormat::Png],
    )
}

#[test]
fn probing_the_alpha_channel_reads_the_header_without_decoding() {
    let mut store = alpha_store();
    assert_eq!(store.probe_alpha_channel(b"img/rgba"), Some(true));
    assert!(store.has_alpha_channel(b"img/rgba.png"));
    assert_eq!(store.probe_alpha_channel(b"img/rgb"), Some(false));
    assert!(!store.has_alpha_channel(b"img/rgb.png"));
    assert!(!store.cached(b"img/rgba.png"), "a probe never decodes");
    assert!(!store.cached(b"img/rgb.png"));
    assert_eq!(store.asset_residency().sync_loads, 0);
    assert_eq!(store.probe_alpha_channel(b"img/missing"), None);
}

#[test]
fn the_probe_agrees_with_the_flag_a_decode_records() {
    let mut store = alpha_store();
    store.resolve(b"img/rgb.png").expect("decode the opaque png");
    assert!(
        !store.has_alpha_channel(b"img/rgb.png"),
        "decode records no alpha channel"
    );
    assert_eq!(store.probe_alpha_channel(b"img/rgba"), Some(true));
    store.resolve(b"img/rgba.png").expect("decode the rgba png");
    assert!(store.has_alpha_channel(b"img/rgba.png"));
}
