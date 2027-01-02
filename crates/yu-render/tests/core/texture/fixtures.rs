use image::Rgba;
use image::RgbaImage;
use yu_diag::Diag;
use yu_gfx::ImageFormat;
use yu_render::core::texture::TextureStore;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::MemSource;

pub(crate) fn png_2x1() -> Vec<u8> {
    let img = RgbaImage::from_fn(2, 1, |x, _| {
        if x == 0 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 255, 0, 128])
        }
    });
    encode_rgba8(2, 1, img.as_raw())
}

pub(crate) fn png_solid(rgba: [u8; 4]) -> Vec<u8> {
    let img = RgbaImage::from_pixel(2, 1, Rgba(rgba));
    encode_rgba8(2, 1, img.as_raw())
}

fn encode_rgba8(width: u32, height: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = rusty_png::Encoder::new(&mut out, width, height);
    encoder.set_color(rusty_png::ColorType::Rgba);
    encoder.set_depth(rusty_png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("encode fixture png");
    writer.write_image_data(data).expect("encode fixture png");
    writer.finish().expect("encode fixture png");
    out
}

pub(crate) fn png_rgb_solid(rgb: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = rusty_png::Encoder::new(&mut out, 2, 1);
    encoder.set_color(rusty_png::ColorType::Rgb);
    encoder.set_depth(rusty_png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("encode fixture png");
    writer.write_image_data(&rgb.repeat(2)).expect("encode fixture png");
    writer.finish().expect("encode fixture png");
    out
}

pub(crate) fn store(files: &[(&[u8], Vec<u8>)], order: Vec<ImageFormat>) -> TextureStore {
    let mut source = MemSource::new();
    for (path, bytes) in files {
        source.insert(path, bytes.clone()).expect("insert");
    }
    TextureStore::new(Box::new(source), order)
}

#[derive(Clone)]
pub(crate) struct CountingSource {
    pub inner: yu_vfs::SharedMem,
    pub opens: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl DataSource for CountingSource {
    fn open(&self, path: &LookupKey) -> Result<Vec<u8>, Diag> {
        self.opens.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.inner.open(path)
    }

    fn exists(&self, path: &LookupKey) -> bool {
        self.inner.exists(path)
    }

    fn list(&self, path: &LookupKey) -> Result<Vec<yu_vfs::Entry>, Diag> {
        self.inner.list(path)
    }

    fn source_name(&self) -> &str {
        "counting"
    }
}

pub(crate) fn wait_prefetch_idle(store: &mut TextureStore) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        store.drain_prefetch();
        let idle = store.prefetch.as_ref().is_some_and(|worker| worker.pending.is_empty());
        if idle {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

pub(crate) fn store_with_tuning(
    files: &[(&[u8], Vec<u8>)],
    order: Vec<ImageFormat>,
    tuning: yu_render::core::RenderTuning,
) -> TextureStore {
    let mut source = MemSource::new();
    for (path, bytes) in files {
        source.insert(path, bytes.clone()).expect("insert");
    }
    TextureStore::new_with_tuning(Box::new(source), order, tuning)
}

pub(crate) fn png_solid_size(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let img = RgbaImage::from_pixel(width, height, Rgba(rgba));
    encode_rgba8(width, height, img.as_raw())
}
