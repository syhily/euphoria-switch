use std::cell::RefCell;
use std::rc::Rc;

use yu_engine::capture::GfxCapture;
use yu_gfx::GfxConfig;
use yu_gfx::LayerCapture;
use yu_gfx::Viewport;
use yu_gfx::state::FallbackReason;
use yu_gfx::state::GfxState;
use yu_model::value::Value;
use yu_test_support::soft::TextureStore;
use yu_vfs::MemSource;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

type SharedStore = Rc<RefCell<TextureStore>>;

fn merged_scene(budget: yu_gfx::state::CatchUpBudget) -> (GfxState, SharedStore) {
    let table = screen_copy_table();
    let store: SharedStore = Rc::new(RefCell::new(TextureStore::new(Box::new(MemSource::new()), Vec::new())));
    let mut config = GfxConfig::new(Viewport::new(2, 1));
    config.catch_up = budget;
    let mut gfx = GfxState::new(table.clone(), config);
    for (id, file, z, x) in [("A", "a", 10, 1), ("B", "b", 20, 0)] {
        gfx.on_event(&call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(id.as_bytes().to_vec())),
                arg(&table, "CG", "FILE", Value::Str(file.as_bytes().to_vec())),
                arg(&table, "CG", "Z", Value::Int(z)),
                arg(&table, "CG", "X", Value::Int(x)),
            ],
        ));
    }
    gfx.on_event(&call(
        1,
        "CGACT",
        vec![
            arg(&table, "CGACT", "ID", Value::Str(b"A".to_vec())),
            arg(&table, "CGACT", "ID2", Value::Str(b"B".to_vec())),
            arg(&table, "CGACT", "MERGE", Value::Int(1)),
        ],
    ));
    (gfx, store)
}

fn decode_assets(gfx: &mut GfxState, store: &SharedStore) {
    store
        .borrow_mut()
        .insert_rgba_with_alpha_channel(b"a", 1, 1, vec![255, 0, 0, 128]);
    store.borrow_mut().insert_rgba(b"b", 1, 1, vec![0, 0, 255, 255]);
    let loader = Rc::clone(store);
    gfx.set_asset_loader(move |key| loader.borrow_mut().load_shared(key));
}

#[test]
fn save_of_a_merged_layer_reads_the_processed_pixels() {
    let (mut gfx, store) = merged_scene(Default::default());
    assert!(
        !gfx.images().is_empty(),
        "the merge stays in the replay log while the assets are undecoded"
    );
    decode_assets(&mut gfx, &store);
    let mut capture = GfxCapture::with_store(Rc::clone(&store), SharedMem::new());
    let image = capture.capture(&gfx, b"B").unwrap().expect("layer B pixels");
    assert_eq!(image.rgba, [127, 0, 127, 255], "SAVE reads the merged pixels");
    let stats = gfx.catch_up_stats();
    assert_eq!(stats.attempts, 1);
    assert_eq!(stats.image_cache_hits, 0);
}

#[test]
fn save_catch_up_matches_the_soft_reference_pixel() {
    let (mut gfx, store) = merged_scene(Default::default());
    decode_assets(&mut gfx, &store);
    let mut capture = GfxCapture::with_store(Rc::clone(&store), SharedMem::new());
    let image = capture.capture(&gfx, b"B").unwrap().expect("layer B pixels");
    let mut renderer =
        yu_test_support::soft::SoftRenderer::new(TextureStore::new(Box::new(MemSource::new()), Vec::new()));
    renderer
        .textures_mut()
        .insert_rgba_with_alpha_channel(b"a", 1, 1, vec![255, 0, 0, 128]);
    renderer.textures_mut().insert_rgba(b"b", 1, 1, vec![0, 0, 255, 255]);
    let out = renderer.render_frame(&gfx.frame());
    assert_eq!(
        out.surface.rgba[0..4],
        image.rgba,
        "B at x=0 is opaque, so the screen pixel equals the layer pixel"
    );
}

#[test]
fn save_over_the_canvas_budget_keeps_the_unprocessed_path_with_a_diagnostic() {
    let (mut gfx, store) = merged_scene(yu_gfx::state::CatchUpBudget {
        max_canvas_pixels: 0,
        ..Default::default()
    });
    decode_assets(&mut gfx, &store);
    let mut capture = GfxCapture::with_store(Rc::clone(&store), SharedMem::new());
    let image = capture
        .capture(&gfx, b"B")
        .unwrap()
        .expect("the raw asset still answers");
    assert_eq!(image.rgba, [0, 0, 255, 255]);
    assert_eq!(gfx.catch_up_stats().fallbacks(FallbackReason::CanvasBudget), 1);
    gfx.on_event(&yu_model::event::VmEvent::FrameEnd { frame: 1 });
    assert!(
        gfx.diagnostics().iter().any(|d| d.code == "gfx.catchup.fallback"),
        "{:?}",
        gfx.diagnostics()
    );
}
