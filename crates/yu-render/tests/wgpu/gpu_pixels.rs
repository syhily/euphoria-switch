use yu_render::wgpu::GpuContext;
use yu_render::wgpu::surfaces::GpuPixels;
use yu_render::wgpu::surfaces::TexRef;
use yu_render::wgpu::surfaces::gpu_pixel_holders_by_id;
use yu_render::wgpu::surfaces::gpu_pixel_registry;
use yu_render::wgpu::surfaces::leak_strong_handle;

fn texref(ctx: &GpuContext, id: u64, width: u32, height: u32) -> TexRef {
    let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("gpu_pixels test"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        texture_binding_view_dimension: None,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    TexRef {
        id,
        width,
        height,
        texture,
        view,
    }
}

#[track_caller]
fn shared(pixels: &GpuPixels) -> GpuPixels {
    pixels.share()
}

#[test]
fn gpu_shares_are_attributed_to_their_call_sites_and_vanish_with_the_last_holder() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let baseline = gpu_pixel_registry().textures;
    let owner = GpuPixels::new(texref(&ctx, 9001, 8, 4));
    let other = shared(&owner);
    assert_eq!(
        gpu_pixel_registry().textures,
        baseline + 1,
        "a texture counts once however many handles"
    );
    let holders = gpu_pixel_holders_by_id(9001);
    assert_eq!(holders.len(), 2, "{holders:?}");
    assert!(
        holders
            .iter()
            .any(|holder| holder.file.ends_with("tests/wgpu/gpu_pixels.rs") && holder.bytes == 128),
        "{holders:?}"
    );
    assert!(other.strong_count() == 2 && !other.is_exclusive());
    drop(owner);
    assert_eq!(
        gpu_pixel_holders_by_id(9001).len(),
        1,
        "the dropped share leaves its site"
    );
    let weak = other.weak();
    drop(other);
    assert!(
        gpu_pixel_holders_by_id(9001).is_empty(),
        "the last drop removes the live entry"
    );
    let upgraded = weak.upgrade();
    assert!(upgraded.is_none(), "nothing keeps the texture alive");
    assert_eq!(gpu_pixel_registry().textures, baseline);
}

#[test]
fn an_exclusive_handle_reclaims_its_texture_and_a_shared_one_does_not() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let sole = GpuPixels::new(texref(&ctx, 9002, 2, 2));
    let reclaimed = sole.take_exclusive();
    assert!(reclaimed.as_ref().is_ok_and(|tex| tex.id == 9002));
    assert!(
        gpu_pixel_holders_by_id(9002).is_empty(),
        "the unwrap released the registration"
    );
    let held = GpuPixels::new(texref(&ctx, 9003, 2, 2));
    let keep = shared(&held);
    let refused = held.take_exclusive();
    assert!(refused.is_err(), "a shared handle stays registered");
    assert_eq!(gpu_pixel_holders_by_id(9003).len(), 2);
    drop((keep, refused));
    assert!(gpu_pixel_holders_by_id(9003).is_empty());
}

#[test]
fn the_renderer_registry_names_call_sites_after_a_frame_and_empties_on_reset() {
    let Some(mut renderer) = crate::support::try_test_renderer() else {
        return;
    };
    let frame = yu_gfx::CompositorFrame::new(1, yu_gfx::Viewport::new(16, 16));
    renderer.render_frame(&frame).expect("frame");
    let registry = renderer.texture_registry();
    let census = renderer.texture_census();
    assert_eq!(
        census.registry,
        registry.len(),
        "the census counts registered textures once"
    );
    for (id, holders) in &registry {
        let named = renderer.texture_holders(*id);
        assert_eq!(named.len(), holders.len(), "texture {id}: {holders:?} vs {named:?}");
        assert!(
            named
                .iter()
                .all(|holder| holder.file.contains("/yu-render/src/") && holder.line > 0),
            "texture {id}: {named:?}"
        );
    }
    renderer.reset();
    let census = renderer.texture_census();
    assert_eq!(census.registry, 0, "{census:?}");
}

#[test]
fn a_strong_gpu_handle_outside_the_registry_fails_the_debug_check() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let owner = GpuPixels::new(texref(&ctx, 9004, 4, 4));
    let leaked = leak_strong_handle(&owner);
    assert_eq!(leaked.strong_count(), 2);
    let caught = std::panic::catch_unwind(gpu_pixel_registry);
    assert!(caught.is_err(), "the registry must see the unregistered handle");
    drop(leaked);
    assert_eq!(gpu_pixel_holders_by_id(9004).len(), 1);
}
