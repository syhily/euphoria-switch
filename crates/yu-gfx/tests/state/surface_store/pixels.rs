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

fn release_store(scene: &mut Scene, keys: &[&[u8]]) {
    scene.keepalive.clear();
    for key in keys {
        scene.assets.forget(key);
    }
}

#[test]
fn store_held_pixels_stay_until_the_store_drops_them_then_evict_and_reload() {
    let decodes = Rc::new(Cell::new(0));
    let (mut scene, layers) = copy_scene(20, &decodes);
    scene.state.surfaces.set_cpu_pixel_budget(0);
    scene.state.surfaces.set_cpu_pixel_warm_ticks(1);
    for frame in 1..=6 {
        tick(&mut scene, frame);
    }
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (2 * MERGED_BYTES, 2),
        "pixels a store still holds are never evicted: the registry could not free them"
    );
    assert_eq!(scene.state.surfaces.surface_stats().cpu_pixel_evictions, 0);
    release_store(&mut scene, &[b"a.png", b"b.png"]);
    for frame in 7..=11 {
        tick(&mut scene, frame);
    }
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (0, 0),
        "forty holders sharing two released leaves drain in five ticks of eight evictions"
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
    release_store(&mut scene, &[b"b.png"]);
    for frame in 12..=14 {
        tick(&mut scene, frame);
    }
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (MERGED_BYTES, 1),
        "a reloaded copy stays resident: rebuilding a lazy result is a decode or a GPU read"
    );
    assert_eq!(decodes.get(), 1, "the resident reload is never decoded again");
}

#[test]
fn cpu_pixels_read_every_tick_stay_resident() {
    let decodes = Rc::new(Cell::new(0));
    let (mut scene, _layers) = copy_scene(2, &decodes);
    release_store(&mut scene, &[b"a.png", b"b.png"]);
    scene.state.surfaces.set_cpu_pixel_budget(0);
    scene.state.surfaces.set_cpu_pixel_warm_ticks(1);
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
    release_store(&mut scene, &[b"a.png", b"b.png"]);
    scene.state.assets.clear_asset_loader();
    scene.state.surfaces.set_cpu_pixel_budget(0);
    scene.state.surfaces.set_cpu_pixel_warm_ticks(1);
    tick(&mut scene, 1);
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (2 * MERGED_BYTES, 2),
        "without a loader nothing can be reloaded, so nothing is evicted"
    );
}

fn fill(rgba: [u8; 4]) -> yu_gfx::FrozenSurface {
    use yu_gfx::surface::composite::Composite;
    use yu_gfx::surface::composite::PendingCache;

    Composite::new(yu_gfx::SizeU32 { width: 2, height: 2 }, rgba)
        .finish(&PendingCache::default())
        .expect("a composite without inputs is a fill")
}

fn composite_snapshot() -> yu_gfx::FrozenSurface {
    use yu_gfx::FilterMode;
    use yu_gfx::FilterSource;
    use yu_gfx::MipFilter;
    use yu_gfx::TextureFilter;
    use yu_gfx::surface::composite::Composite;
    use yu_gfx::surface::composite::CompositeLayerInput;
    use yu_gfx::surface::composite::PendingCache;

    let mut composite = Composite::new(yu_gfx::SizeU32 { width: 2, height: 2 }, [0, 0, 0, 0]);
    for rgba in [BLUE, HALF_RED] {
        let layer = yu_gfx::Layer::default();
        let pushed = composite.push(CompositeLayerInput {
            surface: fill(rgba),
            extent: yu_gfx::SizeU32 { width: 2, height: 2 },
            x: 0,
            y: 0,
            layer: &layer,
            pixel_alpha: false,
            filters: TextureFilter {
                mag: FilterMode::Linear,
                min: FilterMode::Linear,
                mip: MipFilter::None,
                source: FilterSource::Placeholder,
            },
            transition: None,
        });
        assert!(pushed.is_some(), "a full-canvas fill is a composite input");
    }
    composite.finish(&PendingCache::default()).expect("two inputs compose")
}

#[test]
fn a_frozen_composite_keeps_its_plan_until_materialized_and_then_stays_pinned() {
    let decodes = Rc::new(Cell::new(0));
    let mut scene = scene_with_counting_loader(&decodes);
    let snapshot = composite_snapshot();
    scene.cg("S0", "", 0);
    let node = scene.state.tree.nodes.get_mut(&layer_id("S0")).expect("snapshot layer");
    Rc::make_mut(&mut node.layer).display_rect = Some(yu_gfx::layer::CopyId(0));
    scene.state.surfaces.frozen_pixels.insert(
        yu_gfx::layer::CopyId(0),
        yu_gfx::state::node::FrozenVersion {
            owner: layer_id("S0"),
            surface: snapshot,
            tinted_glyph: false,
        },
    );
    scene.state.surfaces.set_cpu_pixel_budget(0);
    let tiers = scene.state.surfaces.cpu_pixel_tiers();
    assert_eq!(
        (tiers.bytes, tiers.rebuildable_bytes),
        (0, 0),
        "an unmaterialized composite holds no cpu pixels"
    );
    let executed = yu_gfx::surface::composite::composite_execute_ns();
    let surface = &scene.state.surfaces.frozen_pixels[&yu_gfx::layer::CopyId(0)].surface;
    let pixels = surface.read_pixels(yu_gfx::HoldKind::Readback).expect("materialized");
    let expected = pixels.get().rgba.clone();
    assert_eq!(expected.len(), 2 * 2 * 4);
    assert!(
        yu_gfx::surface::composite::composite_execute_ns() > executed,
        "materializing executes the plan once"
    );
    let tiers = scene.state.surfaces.cpu_pixel_tiers();
    assert_eq!(
        (tiers.bytes, tiers.pinned_bytes, tiers.hot_bytes),
        (expected.len(), expected.len(), expected.len()),
        "the materialized composite is hot this tick and pinned: its plan is gone"
    );
    tick(&mut scene, 1);
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger().0,
        expected.len(),
        "a pinned composite survives a zero budget"
    );
    assert_eq!(decodes.get(), 0, "nothing decoded: fill inputs carry no pixels");
}

#[test]
fn reloads_after_eviction_record_their_idle_gap() {
    let decodes = Rc::new(Cell::new(0));
    let (mut scene, layers) = copy_scene(2, &decodes);
    release_store(&mut scene, &[b"a.png", b"b.png"]);
    scene.state.surfaces.set_cpu_pixel_budget(0);
    scene.state.surfaces.set_cpu_pixel_warm_ticks(1);
    tick(&mut scene, 1);
    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(
        stats.cpu_pixel_evictions, 4,
        "two snapshots and their two slot versions were evicted"
    );
    assert_eq!(stats.cpu_pixel_reloads, 0, "evicting never reloads");
    let version = scene.state.surfaces.surface_version(&layers[0]).expect("copy version");
    version.read_pixels(yu_gfx::HoldKind::Readback).expect("reloaded");
    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(stats.cpu_pixel_reloads, 1);
    assert_eq!(stats.cpu_pixel_reload_gaps[0], 1, "the reload came within a second");
    assert_eq!(decodes.get(), 1, "the reload decodes once");
    let surface = scene
        .state
        .surfaces
        .frozen_surface(yu_gfx::layer::CopyId(1))
        .expect("the other snapshot");
    surface.read_pixels(yu_gfx::HoldKind::Readback).expect("reloaded");
    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(stats.cpu_pixel_reloads, 2);
    assert_eq!(stats.cpu_pixel_reload_gaps[0], 2);
    assert_eq!(decodes.get(), 2, "the second reload decodes once");
    assert!(
        stats.cpu_hot_bytes >= 2 * MERGED_BYTES,
        "both reloaded leaves are hot in the tick that read them: {}",
        stats.cpu_hot_bytes
    );
}

fn big_scene(decodes: &Rc<Cell<usize>>) -> (Scene, yu_gfx::layer::LayerId) {
    let mut scene = Scene::new();
    let decodes = Rc::clone(decodes);
    scene.state.assets.set_asset_loader(move |key, kind| {
        decodes.set(decodes.get() + 1);
        (key == b"big.png").then(|| {
            yu_gfx::Pixels::new_as(
                Texture {
                    width: 600,
                    height: 600,
                    rgba: vec![7; 600 * 600 * 4],
                },
                kind,
            )
        })
    });
    scene.cg("BIG", "big.png", 0);
    scene.publish_sized(b"big.png", &vec![7; 600 * 600 * 4], 600, 600);
    scene.copy2("BIG", "BIGCOPY");
    (scene, layer_id("BIGCOPY"))
}

#[test]
fn cpu_pixel_budget_derives_from_the_hot_window_peak_under_the_platform_cap() {
    const MIB: usize = 1024 * 1024;
    let decodes = Rc::new(Cell::new(0));
    let (mut scene, layer) = big_scene(&decodes);
    assert_eq!(
        scene.state.surfaces.cpu_pixel_budget(),
        MIB,
        "before any tick the budget is the 1 MiB floor"
    );
    scene.state.surfaces.set_cpu_pixel_budget_cap(8 * MIB);
    for frame in 1..=3 {
        scene.state.on_event(&VmEvent::FrameStart { frame });
        let hot = scene
            .state
            .surfaces
            .surface_version(&layer)
            .expect("copy version")
            .read_pixels(yu_gfx::HoldKind::Readback)
            .expect("pixels");
        assert_eq!(hot.bytes(), 600 * 600 * 4);
        scene.state.on_event(&VmEvent::FrameEnd { frame });
    }
    let expected = 600 * 600 * 4 * 3 / 2;
    assert_eq!(
        scene.state.surfaces.cpu_pixel_hot_peak(),
        600 * 600 * 4,
        "the window records the per-tick hot peak"
    );
    assert_eq!(
        scene.state.surfaces.cpu_pixel_budget(),
        expected,
        "the budget is 1.5x the hot peak once that exceeds the floor"
    );
    assert_eq!(decodes.get(), 0, "hot leaves never reload");
    scene.state.surfaces.set_cpu_pixel_budget_cap(2 * MIB);
    assert_eq!(
        scene.state.surfaces.cpu_pixel_budget(),
        2 * MIB,
        "the platform cap clamps the derived budget"
    );
    release_store(&mut scene, &[b"big.png"]);
    scene.state.surfaces.set_cpu_pixel_budget(0);
    assert_eq!(
        scene.state.surfaces.cpu_pixel_budget(),
        0,
        "a pinned budget overrides the derivation"
    );
    tick(&mut scene, 4);
    assert_ne!(
        scene.state.surfaces.cpu_pixel_ledger().0,
        0,
        "a leaf read last tick is still warm at the next FrameEnd"
    );
    tick(&mut scene, 5);
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger(),
        (0, 0),
        "the pinned zero budget still evicts the cold copy"
    );
}

#[test]
fn l0_pixels_over_the_budget_report_a_diag() {
    let decodes = Rc::new(Cell::new(0));
    let (mut scene, layer) = big_scene(&decodes);
    scene.state.surfaces.set_cpu_pixel_budget(0);
    scene.state.on_event(&VmEvent::FrameStart { frame: 1 });
    let _ = scene
        .state
        .surfaces
        .surface_version(&layer)
        .expect("copy version")
        .read_pixels(yu_gfx::HoldKind::Readback)
        .expect("pixels");
    scene.state.on_event(&VmEvent::FrameEnd { frame: 1 });
    let over = scene
        .state
        .diag
        .diagnostics()
        .into_iter()
        .find(|diag| diag.code == "surface.pixels.l0_over_budget")
        .expect("the hot set over a zero budget is reported");
    assert_eq!(over.command, "PIXEL-BUDGET");
    assert_eq!(
        scene.state.surfaces.cpu_pixel_ledger().0,
        600 * 600 * 4,
        "the hot copy itself is never evicted"
    );
    assert_eq!(decodes.get(), 0);
}
