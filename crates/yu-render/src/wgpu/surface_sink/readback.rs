use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::rc::Weak;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenSurface;
use yu_gfx::Pixels;
use yu_gfx::surface::Texture;

use crate::wgpu::surface_sink::shared::SinkShared;
use crate::wgpu::surfaces::TexRef;

pub(crate) fn released_diag() -> Diag {
    Diag::recoverable("gpu.surface_sink.released", Boundary::Platform)
        .with_detail("the surface sink was released before this read")
}

thread_local! {
    static CLOSURE_HELD: RefCell<HashMap<u64, (u32, usize)>> = RefCell::new(HashMap::new());
}

pub(crate) fn closure_held_textures() -> (usize, usize) {
    CLOSURE_HELD.with(|held| {
        held.borrow()
            .values()
            .fold((0usize, 0usize), |(count, bytes), (_, bytes_of_one)| {
                (count + 1, bytes + bytes_of_one)
            })
    })
}

struct HeldTexture {
    owner: Weak<RefCell<SinkShared>>,

    texture: Rc<TexRef>,
}

impl Drop for HeldTexture {
    fn drop(&mut self) {
        let id = self.texture.id;
        CLOSURE_HELD.with(|held| {
            let mut held = held.borrow_mut();
            match held.get_mut(&id) {
                Some((refs, _)) if *refs > 1 => *refs -= 1,
                _ => {
                    held.remove(&id);
                }
            }
        });
    }
}

impl HeldTexture {
    fn new(owner: &Weak<RefCell<SinkShared>>, texture: &Rc<TexRef>) -> Self {
        CLOSURE_HELD.with(|held| {
            let mut held = held.borrow_mut();
            let entry = held.entry(texture.id).or_insert_with(|| (0, texture.bytes()));
            entry.0 += 1;
        });
        Self {
            owner: Weak::clone(owner),
            texture: Rc::clone(texture),
        }
    }
}

impl SinkShared {
    pub(crate) fn source_pixels_shared(&self, surface: &FrozenSurface) -> Result<Option<Pixels>, Diag> {
        if self.resident(surface) {
            return Ok(None);
        }
        surface.read_pixels().map(Some)
    }

    pub(crate) fn readable(&self, texture: &Rc<TexRef>) -> yu_gfx::surface::composite::GpuReadback {
        let held = HeldTexture::new(&self.owner, texture);
        Rc::new(move || {
            held.owner.upgrade().map_or_else(
                || Err(released_diag()),
                |shared| shared.borrow_mut().read_back(&held.texture),
            )
        })
    }

    pub(crate) fn readable_region(&self, texture: &Rc<TexRef>) -> yu_gfx::surface::composite::GpuRegionRead {
        let held = HeldTexture::new(&self.owner, texture);
        Rc::new(move |region| {
            held.owner.upgrade().map_or_else(
                || Err(released_diag()),
                |shared| shared.borrow_mut().read_back_region(&held.texture, region),
            )
        })
    }

    pub(crate) fn read_point(&mut self) {
        if self.submit() {
            self.stats.readpoint_submits = self.stats.readpoint_submits.saturating_add(1);
        }
    }

    pub(crate) fn readback_encoder(&self) -> wgpu::CommandEncoder {
        self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yu-backend-wgpu surface sink readback"),
        })
    }

    pub(crate) fn note_readback_failure(&mut self, diag: &Diag, width: u32, height: u32) {
        self.stats.readback_failures = self.stats.readback_failures.saturating_add(1);
        log::warn!(target: "yu-render", "[surface-sink] readback {width}x{height} failed: {diag}");
    }

    pub(crate) fn note_readback(&mut self, started: std::time::Instant, bytes: usize) {
        self.stats.readbacks = self.stats.readbacks.saturating_add(1);
        self.stats.readback_bytes = self.stats.readback_bytes.saturating_add(bytes as u64);
        self.readback_samples.push_back(started.elapsed().as_micros() as u64);
        if self.readback_samples.len() > 256 {
            self.readback_samples.pop_front();
        }
        let mut sorted: Vec<u64> = self.readback_samples.iter().copied().collect();
        sorted.sort_unstable();
        let percentile = |q: usize| {
            sorted
                .get((sorted.len().saturating_sub(1)) * q / 100)
                .copied()
                .unwrap_or(0)
        };
        self.stats.readback_p50_us = percentile(50);
        self.stats.readback_p95_us = percentile(95);
        self.stats.readback_p99_us = percentile(99);
        self.stats.readback_us = self
            .stats
            .readback_us
            .saturating_add(started.elapsed().as_micros() as u64);
    }

    pub(crate) fn read_back(&mut self, texture: &TexRef) -> Result<Pixels, Diag> {
        let started = std::time::Instant::now();
        self.read_point();
        let surface = match self.readback.read_now(
            &self.ctx,
            &texture.texture,
            texture.width,
            texture.height,
            self.readback_encoder(),
        ) {
            Ok(surface) => surface,
            Err(diag) => {
                self.note_readback_failure(&diag, texture.width, texture.height);
                return Err(diag);
            }
        };
        self.note_readback(started, surface.rgba.len());
        Ok(Pixels::new(Texture {
            width: surface.width,
            height: surface.height,
            rgba: surface.rgba,
        }))
    }

    pub(crate) fn read_back_region(
        &mut self,
        texture: &TexRef,
        region: yu_gfx::surface::composite::PixelRegion,
    ) -> Result<Pixels, Diag> {
        let started = std::time::Instant::now();
        let width = region.width.min(texture.width.saturating_sub(region.x));
        let height = region.height.min(texture.height.saturating_sub(region.y));
        if width == 0 || height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.region", Boundary::Platform)
                .with_detail("the pixel block lies outside the texture"));
        }
        self.read_point();
        let surface = match self.readback.read_now_region_shared(
            &self.ctx,
            &texture.texture,
            (region.x, region.y),
            width,
            height,
            self.readback_encoder(),
        ) {
            Ok(surface) => surface,
            Err(diag) => {
                self.note_readback_failure(&diag, width, height);
                return Err(diag);
            }
        };
        self.note_readback(started, surface.rgba.len());
        Ok(Pixels::new(Texture {
            width: surface.width,
            height: surface.height,
            rgba: surface.rgba.clone(),
        }))
    }
}
