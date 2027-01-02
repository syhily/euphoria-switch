use std::cell::Cell;
use std::rc::Rc;

use yu_gfx::Pixels;
use yu_gfx::layer::LayerId;
use yu_gfx::surface::Texture;
use yu_model::event::VmEvent;

use crate::surface_store::BLUE;
use crate::surface_store::HALF_RED;
use crate::surface_store::Scene;
use crate::surface_store::layer_id;

const MERGED_BYTES: usize = 4;

fn scene_with_counting_loader(decodes: &Rc<Cell<usize>>) -> Scene {
    let mut scene = Scene::new();
    let decodes = Rc::clone(decodes);
    scene.state.assets.set_asset_loader(move |key, _kind| {
        decodes.set(decodes.get() + 1);
        let rgba = match key {
            b"a.png" => HALF_RED,
            b"b.png" => BLUE,
            _ => return None,
        };
        Some(Pixels::new_as(
            Texture {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
            },
            yu_gfx::HoldKind::Cache,
        ))
    });
    scene
}

fn tick(scene: &mut Scene, frame: u64) {
    scene.state.on_event(&VmEvent::FrameStart { frame });
    scene.state.on_event(&VmEvent::FrameEnd { frame });
}

fn copy_scene(count: usize, decodes: &Rc<Cell<usize>>) -> (Scene, Vec<LayerId>) {
    let mut scene = scene_with_counting_loader(decodes);
    scene.publish(b"a.png", &HALF_RED);
    scene.publish(b"b.png", &BLUE);
    let sources = ["a.png", "b.png", "a.png"];
    let mut layers = Vec::new();
    for id in 0..count {
        let name = format!("C{id}");
        scene.cg(&name, sources[id % sources.len()], 0);
        scene.copy2(&name, &format!("S{id}"));
        layers.push(layer_id(&format!("S{id}")));
    }
    (scene, layers)
}

#[test]
fn cpu_pixel_ledger_counts_shared_decoded_copies_once() {
    let decodes = Rc::new(Cell::new(0));
    let (scene, _layers) = copy_scene(20, &decodes);
    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(stats.frozen_pixels, 20, "every copy freezes a snapshot");
    assert_eq!(
        (stats.cpu_pixels_bytes, stats.cpu_pixel_storages),
        (2 * MERGED_BYTES, 2),
        "twenty copies of two decoded assets count two leaves"
    );
    assert_eq!(decodes.get(), 0, "building the ledger never decodes");
}

#[test]
fn cpu_pixel_budget_evicts_decoded_copies_and_reloads_them_on_read() {
    let decodes = Rc::new(Cell::new(0));
    let (mut scene, layers) = copy_scene(20, &decodes);
    scene.state.surfaces.set_cpu_pixel_budget(0);
    for frame in 1..=6 {
        tick(&mut scene, frame);
    }
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (0, 0),
        "forty holders sharing two leaves drain in six ticks of eight evictions"
    );
    assert_eq!(
        scene.state.surfaces.frozen_pixels.len(),
        20,
        "snapshots stay referenced"
    );
    assert_eq!(decodes.get(), 0, "evicting never decodes");
    let pixels = scene
        .state
        .surfaces
        .surface_version(&layers[7])
        .expect("copy version")
        .read_pixels(yu_gfx::HoldKind::Readback)
        .expect("reloaded");
    assert_eq!(pixels.get().rgba, BLUE, "the copy reloads the asset it froze");
    assert_eq!(decodes.get(), 1, "the first read after eviction decodes once");
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (MERGED_BYTES, 1),
        "the reloaded texture re-enters the ledger once through its two memos"
    );
    tick(&mut scene, 7);
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (0, 0),
        "the next tick evicts the memo again"
    );
}

#[test]
fn cpu_pixels_read_every_tick_stay_resident() {
    let decodes = Rc::new(Cell::new(0));
    let (mut scene, _layers) = copy_scene(2, &decodes);
    scene.state.surfaces.set_cpu_pixel_budget(0);
    for frame in 1..=3 {
        scene.state.on_event(&VmEvent::FrameStart { frame });
        let hot = scene
            .state
            .surfaces
            .frozen_surface(yu_gfx::layer::CopyId(0))
            .expect("snapshot")
            .read_pixels(yu_gfx::HoldKind::Readback)
            .expect("pixels");
        assert_eq!(hot.get().rgba, HALF_RED);
        scene.state.on_event(&VmEvent::FrameEnd { frame });
    }
    assert_eq!(decodes.get(), 0, "a snapshot read every tick never decodes");
    assert_eq!(
        scene
            .state
            .surfaces
            .frozen_surface(yu_gfx::layer::CopyId(0))
            .map(|surface| surface.cpu_pixels_bytes()),
        Some(MERGED_BYTES),
        "the hot snapshot keeps its pixels across the budget"
    );
}

#[test]
fn cpu_pixels_stay_without_an_asset_loader() {
    let decodes = Rc::new(Cell::new(0));
    let (mut scene, _layers) = copy_scene(4, &decodes);
    scene.state.assets.clear_asset_loader();
    scene.state.surfaces.set_cpu_pixel_budget(0);
    tick(&mut scene, 1);
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (2 * MERGED_BYTES, 2),
        "without a loader nothing can be reloaded, so nothing is evicted"
    );
}
