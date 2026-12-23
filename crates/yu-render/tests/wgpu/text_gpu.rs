use std::sync::Arc;

use yu_render::wgpu::text_gpu::GlyphKeyCache;

fn glyph(rgba: [u8; 4]) -> Arc<yu_font::GlyphImage> {
    Arc::new(yu_font::GlyphImage {
        width: 1,
        height: 1,
        left: 0,
        top: 0,
        advance: 0,
        rgba: rgba.to_vec(),
    })
}

#[test]
fn glyph_shader_validates_with_storage_texture_barrier() {
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wgpu/shaders/text_glyph.wgsl"));
    assert!(source.contains("textureBarrier();"));
    assert!(!source.contains("workgroupBarrier();"));
    let module = naga::front::wgsl::parse_str(source).expect("valid text glyph WGSL");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("text glyph shader must pass naga validation");
}

#[test]
fn glyph_key_cache_dedups_by_arc_and_keeps_pixel_identity_count() {
    let first = glyph([0x11; 4]);
    let same_pixels = glyph([0x11; 4]);
    let other = glyph([0x22; 4]);
    let mut cache = GlyphKeyCache::with_capacity(4);

    let first_key = cache.key_for(&first);

    assert_eq!(cache.key_for(&first), first_key);

    assert_eq!(cache.key_for(&same_pixels), first_key);
    let other_key = cache.key_for(&other);
    assert_ne!(first_key, other_key);

    assert_eq!(cache.by_ptr.len(), 3);
    assert_eq!(first_key, cache.key_for(&same_pixels));
    assert_ne!(cache.key_for(&first), other_key);
}
