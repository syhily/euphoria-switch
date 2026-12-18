use super::*;
use yu_gfx::{CompositorFrame, CopyId, GfxState, TextureRef};

const SIZE: (usize, usize) = (7, 5);
const SEED: u64 = 73;
const SETUP: [Step; 4] = [Create(0), Copy(0, 3, true, None), End(0), Render];

fn cycle(n: usize) -> [Step; 14] {
    let x = 1 + (n % 6) as i64;
    let color = (n as u32).wrapping_mul(0x73429d) | 0xff000000;
    [
        Create(0),
        Copy(0, 1, false, Some([x, 0, 6, 4])),
        Copy(1, 2, true, None),
        Modify(0, Paint(3, color, None)),
        Render,
        End(1),
        Copy(0, 1, false, Some([0, 1, 6 - x, 4])),
        Modify(0, Paint(3, !color, None)),
        End(0),
        Render,
        End(1),
        End(2),
        Render,
        Render,
    ]
}

#[derive(Default)]
struct Monitor {
    reader: Option<CopyId>,
    overhead: Option<usize>,
    frames: usize,
    reused: u64,
    pending: usize,
    pooled: usize,
    samples: Vec<[usize; 6]>,
}

#[cfg(unix)]
fn rss_kib() -> usize {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    assert!(out.status.success());
    std::str::from_utf8(&out.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

impl Monitor {
    fn sample(&mut self, gpu: Option<&mut WgpuRenderer>, frame: &CompositorFrame) {
        let mut sample = [0; 6];
        if let Some(gpu) = gpu {
            gpu.context()
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            let out = gpu.render_frame_streaming(frame).unwrap();
            check_report(&out.report).unwrap();
            let t = gpu.texture_inventory();
            let s = gpu.surface_stats();
            assert_eq!(s.pending, 0);
            assert_eq!(t.surface_owner_ids, s.pooled);
            assert!(s.pooled <= 4);
            assert_eq!(t.textures, s.pooled + 2);
            assert_eq!(s.retirement_submitted, s.retirement_completed);
            sample[..5].copy_from_slice(&[
                s.live_surfaces,
                t.textures,
                t.bytes,
                t.surface_owner_ids,
                t.frozen_versions,
            ]);
        }
        #[cfg(unix)]
        {
            sample[5] = rss_kib();
        }
        self.samples.push(sample);
    }

    fn verify(&self) {
        let names = [
            "surfaces", "textures", "bytes", "owners", "frozen", "rss_kib",
        ];
        let n = self.samples.len();
        assert!(n >= 20);
        for (index, name) in names.iter().enumerate() {
            let median = |window: &[[usize; 6]]| {
                let mut values: Vec<_> = window.iter().map(|s| s[index]).collect();
                values.sort_unstable();
                values[2]
            };
            let early = median(&self.samples[5..10]);
            let late = median(&self.samples[n - 5..]);
            eprintln!("soak: median {name} {early} -> {late}");
            let allowance = if index == 5 {
                (early / 20).max(4096)
            } else {
                0
            };
            assert!(
                late <= early + allowance,
                "{name} growth: {:?}",
                self.samples
            );
        }
    }

    fn frame(
        &mut self,
        runner: &mut Runner,
        frame: &CompositorFrame,
        model: &Model,
        gfx: &GfxState,
        cycles: usize,
    ) -> Result<(), Failure> {
        self.frames += 1;
        let n = self.frames;
        assert_eq!(frame.frame, n as u64);
        let last = n == cycles * 4 + 2;
        let alive = model.layers.iter().flatten().count();
        let nodes = gfx.logical_layer_count();
        let overhead = *self.overhead.get_or_insert(nodes - alive);
        assert_eq!(nodes, alive + overhead, "frame={n}");
        assert_eq!(frame.frozen_pixels.len(), alive, "frame={n}");
        check_report(&runner.soft.render_frame(frame).report)?;
        if let Some(gpu) = &mut runner.gpu {
            let out = gpu
                .render_frame_streaming(frame)
                .map_err(|_| Failure::RenderError)?;
            check_report(&out.report)?;
            gpu.refresh_snapshot_registry();
            let s = gpu.surface_stats();
            let t = gpu.texture_inventory();
            assert!(
                s.last_recycled <= s.retirement_completed
                    && s.retirement_completed <= s.retirement_submitted
            );
            assert!(s.pooled_bytes + s.pending_bytes <= 64 * 1024 * 1024);
            assert_eq!(t.frozen_versions, alive, "frame={n}");
            assert_eq!(t.registered_versions, alive, "frame={n}");
            assert_eq!((t.uploads, t.asset_upload_bytes), (1, 140), "frame={n}");
            self.reused += s.reused;
            self.pending = self.pending.max(s.pending);
            self.pooled = self.pooled.max(s.pooled);
        }
        for (i, bytes) in model.layers.iter().enumerate() {
            let Some(expected) = bytes else { continue };
            let layer = gfx
                .layer(&yu_gfx::path::normalize(NAMES[i], None, false).path)
                .unwrap();
            let TextureRef::Snapshot(id) = layer.texture else {
                panic!("missing snapshot {i} at frame {n}")
            };
            if i == 3 {
                assert_eq!(*self.reader.get_or_insert(id), id);
            }
            compare(
                i,
                &runner
                    .soft
                    .snapshot_surface(id)
                    .ok_or(Failure::Missing(i))?
                    .rgba,
                expected,
            )?;
            if n % 17 == 1 || n == cycles * 4 + 1 {
                if let Some(gpu) = &mut runner.gpu {
                    compare(
                        i,
                        &gpu.read_snapshot(id).ok_or(Failure::Missing(i))?.rgba,
                        expected,
                    )?;
                }
            }
        }
        if last {
            let reader = self.reader.unwrap();
            assert!(runner.soft.snapshot_surface(reader).is_none());
            if let Some(gpu) = &runner.gpu {
                assert!(!gpu.has_snapshot(reader));
            }
        }
        if cycles >= 1000 && n > 1 && (n - 1) % (4 * (cycles / 20)) == 0 {
            self.sample(runner.gpu.as_mut(), frame);
        }
        Ok(())
    }
}

fn stress(cycles: usize, gpu: bool) {
    let mut runner = Runner::new(gpu);
    let stream = SETUP
        .into_iter()
        .chain((0..cycles).flat_map(cycle))
        .chain([End(3), Render]);
    let mut monitor = Monitor::default();
    runner
        .run_stream(SIZE, SEED, stream, |runner, frame, model, gfx| {
            monitor.frame(runner, frame, model, gfx, cycles)
        })
        .unwrap();
    assert_eq!(monitor.frames, cycles * 4 + 2);
    for store in std::iter::once(runner.soft.textures())
        .chain(runner.gpu.as_ref().map(WgpuRenderer::textures))
    {
        assert_eq!((store.decoded_count(), store.evicted_count()), (0, 0));
        assert_eq!((store.cache_len(), store.resident_bytes()), (4, 560));
    }
    if gpu {
        assert!(monitor.pending > 0 && monitor.pooled > 0 && monitor.reused > 0);
        eprintln!(
            "soak: peak_pending={} peak_pool={} reused={}",
            monitor.pending, monitor.pooled, monitor.reused
        );
    }
    if cycles >= 1000 {
        monitor.verify();
    }
    eprintln!(
        "soak: gpu={gpu} cycles={cycles} commands={} frames={}",
        cycles * 10 + 4,
        monitor.frames
    );
}

#[test]
fn persistent_reader_across_rebuilds() {
    stress(64, false);
}

#[test]
#[ignore = "continuous stream, optionally with a GPU adapter"]
fn continuous() {
    let cycles =
        std::env::var("YU_MATRIX_CYCLES").map_or(2500, |s| s.parse().expect("numeric cycle count"));
    assert!((1000..=10_000_000).contains(&cycles));
    stress(cycles, std::env::var("YU_MATRIX_GPU").as_deref() == Ok("1"));
}
