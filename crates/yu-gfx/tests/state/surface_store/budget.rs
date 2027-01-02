use std::cell::Cell;
use std::rc::Rc;

use yu_gfx::FrozenSurface;
use yu_gfx::Pixels;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::state::node::FrozenVersion;
use yu_gfx::surface::Texture;
use yu_gfx::surface::version::gpu_surface;
use yu_model::event::VmEvent;

use crate::surface_store::Scene;
use crate::surface_store::layer_id;

struct DropProbe(Rc<Cell<usize>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

const GPU_PIXELS: [u8; 4] = [9, 8, 7, 255];
const BYTES_PER_SNAPSHOT: usize = 16;

fn gpu_snapshot(drops: &Rc<Cell<usize>>, reads: &Rc<Cell<usize>>) -> FrozenSurface {
    let probe = DropProbe(Rc::clone(drops));
    let reads = Rc::clone(reads);
    gpu_surface(
        SizeU32 { width: 2, height: 2 },
        SizeU32 { width: 2, height: 2 },
        Rc::new(move || {
            let _probe = &probe;
            reads.set(reads.get() + 1);
            Ok(Pixels::new(Texture {
                width: 2,
                height: 2,
                rgba: GPU_PIXELS.repeat(4),
            }))
        }),
    )
}

#[test]
fn a_materialized_gpu_surface_keeps_its_texture_until_released() {
    let drops = Rc::new(Cell::new(0));
    let reads = Rc::new(Cell::new(0));
    let surface = gpu_snapshot(&drops, &reads);
    assert_eq!(surface.gpu_resident_bytes(), BYTES_PER_SNAPSHOT);
    let pixels = surface.read_pixels(yu_gfx::HoldKind::Readback).expect("readback");
    assert_eq!(pixels.get().rgba, GPU_PIXELS.repeat(4));
    assert_eq!(
        (drops.get(), surface.gpu_resident_bytes()),
        (0, BYTES_PER_SNAPSHOT),
        "reading the pixels leaves the gpu copy adoptable by the presenter"
    );
    surface.release_gpu();
    assert!(!surface.gpu_resident_bytes() > 0, "the released copy leaves the ledger");
    assert_eq!(drops.get(), 1);
    assert_eq!(
        surface
            .read_pixels(yu_gfx::HoldKind::Readback)
            .expect("memo")
            .get()
            .rgba,
        GPU_PIXELS.repeat(4)
    );
    assert_eq!(reads.get(), 1, "later reads hit the memo");
}

fn snapshot_scene(count: u64, drops: &Rc<Cell<usize>>, reads: &Rc<Cell<usize>>) -> (Scene, Vec<LayerId>) {
    let mut scene = Scene::new();
    let mut layers = Vec::new();
    for id in 0..count {
        let name = format!("SNAP{id}");
        scene.cg(&name, "", 0);
        let layer = layer_id(&name);
        let copy = CopyId(id);
        let node = scene.state.tree.nodes.get_mut(&layer).expect("snapshot layer");
        Rc::make_mut(&mut node.layer).display_rect = Some(copy);
        scene.state.surfaces.frozen_pixels.insert(
            copy,
            FrozenVersion {
                owner: layer.clone(),
                surface: gpu_snapshot(drops, reads),
                tinted_glyph: false,
            },
        );
        layers.push(layer);
    }
    (scene, layers)
}

#[test]
fn gpu_snapshot_budget_materializes_cold_snapshots_eight_per_tick() {
    let drops = Rc::new(Cell::new(0));
    let reads = Rc::new(Cell::new(0));
    let (mut scene, _layers) = snapshot_scene(20, &drops, &reads);
    assert_eq!(
        scene.state.surfaces.gpu_snapshot_ledger(),
        (20 * BYTES_PER_SNAPSHOT, 20)
    );
    assert_eq!(
        scene.state.surfaces.surface_stats().gpu_snapshot_versions,
        20,
        "the ledger feeds the surface stats"
    );
    scene.state.surfaces.set_gpu_snapshot_budget(0);
    for (tick, remaining) in [(1, 12), (2, 4), (3, 0)] {
        scene.state.on_event(&VmEvent::FrameStart { frame: tick });
        scene.state.on_event(&VmEvent::FrameEnd { frame: tick });
        assert_eq!(
            scene.state.surfaces.gpu_snapshot_ledger(),
            (remaining * BYTES_PER_SNAPSHOT, remaining),
            "tick {tick} materializes at most eight snapshots"
        );
    }
    assert_eq!(
        (reads.get(), drops.get()),
        (20, 20),
        "every snapshot read back once and dropped its closure"
    );
    let pixels = scene.state.surfaces.frozen_pixels[&CopyId(7)]
        .surface
        .read_pixels(yu_gfx::HoldKind::Readback)
        .expect("materialized");
    assert_eq!(pixels.get().rgba, GPU_PIXELS.repeat(4));
    assert_eq!(
        scene.state.surfaces.frozen_pixels.len(),
        20,
        "snapshots stay referenced; only their gpu copy leaves"
    );
}

#[test]
fn gpu_snapshot_budget_keeps_hot_snapshots_on_the_gpu() {
    let drops = Rc::new(Cell::new(0));
    let reads = Rc::new(Cell::new(0));
    let (mut scene, _layers) = snapshot_scene(3, &drops, &reads);
    scene.state.surfaces.set_gpu_snapshot_budget(3 * BYTES_PER_SNAPSHOT);
    scene.state.on_event(&VmEvent::FrameStart { frame: 1 });
    scene.state.on_event(&VmEvent::FrameEnd { frame: 1 });
    assert_eq!(
        reads.get(),
        0,
        "a ledger within the budget keeps every snapshot resident"
    );
    assert_eq!(scene.state.surfaces.gpu_snapshot_ledger(), (3 * BYTES_PER_SNAPSHOT, 3));
}
