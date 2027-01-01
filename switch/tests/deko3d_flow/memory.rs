use euphoria_switch::deko3d::MemoryStats;
use euphoria_switch::deko3d::memory_stats;
use wgpu_hal as hal;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

use crate::suite::assert_no_leaks;
use crate::suite::buffer_desc;
use crate::suite::instance;
use crate::suite::public_open;
use crate::suite::serial_lock;
use crate::suite::state;
use crate::suite::texture_desc;

fn assert_reconciled(what: &str) -> MemoryStats {
    let (blocks, bytes) = state().lock().live_totals();
    let stats = memory_stats();
    assert_eq!(
        (stats.blocks(), stats.bytes() as u64),
        (blocks, bytes),
        "{what}: the hal accounts {:?} but the mock holds {blocks} blocks / {bytes} bytes",
        stats
    );
    stats
}

fn dedicated_image_desc() -> hal::TextureDescriptor<'static> {
    let mut desc = texture_desc(wgpu_types::TextureUses::RESOURCE | wgpu_types::TextureUses::COLOR_TARGET);
    desc.size.width = 456;
    desc.size.height = 256;
    desc
}

#[test]
fn hal_memory_stats_reconcile_with_the_mock_memblocks() {
    let _guard = serial_lock();
    let before = assert_reconciled("before open");
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let opened = assert_reconciled("after open");
    assert!(opened.code_blocks > before.code_blocks, "the code block is accounted");
    assert!(opened.peak_blocks >= opened.blocks());

    // SAFETY: every resource is created and destroyed once through the public HAL device contract.
    unsafe {
        use hal::Device as _;

        let desc = dedicated_image_desc();
        let mut textures = Vec::new();
        for _ in 0..3 {
            textures.push(dev_create_texture(&open.device, &desc));
        }
        let with_images = assert_reconciled("three dedicated images");
        assert_eq!(with_images.image_blocks, opened.image_blocks + 3);
        assert!(with_images.image_bytes >= opened.image_bytes + 3 * 456 * 256 * 4);

        let buffer = open.device.create_buffer(&buffer_desc("reconcile", 300_000)).unwrap().0;
        let with_buffer = assert_reconciled("buffer");
        assert!(with_buffer.buffer_blocks > with_images.buffer_blocks);

        open.device.destroy_buffer(buffer);
        for texture in textures.drain(..) {
            open.device.destroy_texture(texture);
        }
        let closed = assert_reconciled("after destroy");
        assert_eq!(closed.image_blocks, opened.image_blocks);
        assert!(closed.peak_bytes >= with_buffer.bytes());
    }
    drop(open);
    assert_reconciled("after close");
    assert_eq!(
        memory_stats().blocks(),
        0,
        "the device blocks are accounted back to zero"
    );
    assert_no_leaks();
}

unsafe fn dev_create_texture(
    device: &<euphoria_switch::deko3d::Api as hal::Api>::Device,
    desc: &hal::TextureDescriptor<'static>,
) -> <euphoria_switch::deko3d::Api as hal::Api>::Texture {
    // SAFETY: the caller owns the live device and destroys each texture once.
    unsafe { hal::Device::create_texture(device, desc) }.unwrap()
}

#[test]
fn memblock_probe_reconciles_every_batch_on_the_mock_hal() {
    let _guard = serial_lock();
    let ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL),
        instance: Some(instance().into_wgpu()),
        ..Default::default()
    })
    .unwrap();
    let mut lines = Vec::new();
    euphoria_switch::scene::memblock_probe(&ctx, &mut |line| lines.push(line.to_owned())).unwrap();
    assert_eq!(lines.len(), 9, "{lines:?}");
    assert!(
        lines[0].starts_with("probe 32 x 456x256 textures: image blocks=33 bytes=16781312"),
        "{lines:?}"
    );
    assert!(
        lines[8].starts_with("probe released every block: peak=266/137633792B"),
        "{lines:?}"
    );
    drop(ctx);
    assert_eq!(memory_stats().blocks(), 0, "the probe leaves nothing behind");
    assert_no_leaks();
}
