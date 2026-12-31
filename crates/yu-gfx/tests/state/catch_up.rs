use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerId;
use yu_gfx::state::CatchUpBudget;
use yu_gfx::state::FallbackReason;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::state::TextPaintRequest;
use yu_gfx::state::frame::TextureSampler;
use yu_gfx::surface::ResidentAssets;
use yu_gfx::surface::Texture;
use yu_gfx::table::ParamTable;
use yu_gfx::text::TextDraw;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

const MERGED: [u8; 4] = [127, 0, 127, 255];

const HALF_RED: [u8; 4] = [255, 0, 0, 128];

struct NoSampler;

impl TextureSampler for NoSampler {
    fn size(&mut self, _: &yu_gfx::TextureRef) -> Option<yu_gfx::SizeU32> {
        None
    }

    fn sample(&mut self, _: &yu_gfx::TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
        None
    }
}

struct Scene {
    state: GfxState,
    assets: ResidentAssets,
    keepalive: Vec<Rc<Texture>>,
    table: ParamTable,
}

fn layer_id(name: &str) -> LayerId {
    yu_gfx::path::normalize(name.as_bytes(), None, false).path
}

fn table() -> ParamTable {
    let command = |name: &str, args: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: args.len() as u8,
        args: args
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "ID2" | "ID3" | "FILE")),
                kind: 0,
            })
            .collect(),
    };
    ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![
                command("CG", &["ID", "FILE", "Z", "X", "Y"]),
                command(
                    "CGACT",
                    &[
                        "ID",
                        "ID2",
                        "ID3",
                        "SET",
                        "SET2",
                        "SETSTR",
                        "X",
                        "Y",
                        "X2",
                        "Y2",
                        "SX",
                        "SY",
                        "MERGE",
                        "MERGE2",
                        "MEIDO",
                        "BLUR",
                        "TRANSITION",
                        "RECTPAINT3",
                        "SIZE2",
                        "COPY2",
                        "SWAP2",
                        "TEXT",
                    ],
                ),
                command("CGEND", &["ID"]),
                command("CGINFO", &["ID", "ONMOUSE", "ONMOUSE2", "COLOR", "SET", "SET2"]),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

impl Scene {
    fn new(budget: CatchUpBudget) -> Self {
        let table = table();
        let config = GfxConfig::new(Viewport::new(8, 8));
        let mut config = config;
        config.catch_up = budget;
        let mut state = GfxState::new(table.clone(), config);
        let assets = ResidentAssets::default();
        state.set_resident_assets(assets.clone());
        Self {
            state,
            assets,
            keepalive: Vec::new(),
            table,
        }
    }

    fn arg(&self, cmd: &str, name: &str, value: Value) -> ArgValue {
        let slot = self
            .table
            .params(cmd)
            .unwrap()
            .iter()
            .position(|p| p.name == name)
            .unwrap() as u8;
        ArgValue::new(slot, value)
    }

    fn call(&mut self, frame: u64, name: &str, args: Vec<ArgValue>) {
        self.state.on_event(&VmEvent::DomainCall {
            frame,
            domain: Domain::Graphics,
            name: name.into(),
            args,
            script: None,
            pc: None,
        });
    }

    fn cg(&mut self, name: &str, file: &str, z: i64) {
        self.call(
            1,
            "CG",
            vec![
                self.arg("CG", "ID", Value::Str(name.as_bytes().to_vec())),
                self.arg("CG", "FILE", Value::Str(file.as_bytes().to_vec())),
                self.arg("CG", "Z", Value::Int(z)),
            ],
        );
    }

    fn merge(&mut self, upper: &str, lower: &str) {
        self.call(
            1,
            "CGACT",
            vec![
                self.arg("CGACT", "ID", Value::Str(upper.as_bytes().to_vec())),
                self.arg("CGACT", "ID2", Value::Str(lower.as_bytes().to_vec())),
                self.arg("CGACT", "MERGE", Value::Int(1)),
            ],
        );
    }

    fn paint(&mut self, target: &str, color: i64) {
        self.call(
            1,
            "CGACT",
            vec![
                self.arg("CGACT", "ID", Value::Str(target.as_bytes().to_vec())),
                self.arg("CGACT", "RECTPAINT3", Value::Int(1)),
                self.arg("CGACT", "SET", Value::Int(color)),
            ],
        );
    }

    fn publish_sized(&mut self, key: &[u8], rgba: &[u8], width: u32, height: u32) {
        let texture = Rc::new(Texture {
            width,
            height,
            rgba: rgba.to_vec(),
        });
        self.assets.publish(Rc::from(key), &texture);
        self.keepalive.push(texture);
    }

    fn publish(&mut self, key: &[u8], rgba: &[u8]) {
        self.publish_sized(key, rgba, 1, 1);
    }

    fn publish_merged_pair(&mut self) {
        self.publish(b"a.png", &HALF_RED);
        self.publish(b"b.png", &[0, 0, 255, 255]);
    }

    fn pixels(&self, name: &str) -> Option<Vec<u8>> {
        self.state
            .processed_layer_pixels(&layer_id(name))
            .map(|texture| texture.rgba.clone())
    }

    fn flush(&mut self) {
        self.state.on_event(&VmEvent::FrameEnd { frame: 1 });
    }

    fn fallbacks(&self, reason: FallbackReason) -> u64 {
        self.state.catch_up_stats().fallbacks(reason)
    }

    fn install_solid_text_painter(&mut self, color: [u8; 4]) {
        self.state.set_text_rasterizer(move |request| {
            let (x, y) = match &request {
                TextPaintRequest::Draw(draw) => (draw.x, draw.y),
                TextPaintRequest::Layout(layout) => layout.origin,
            };
            Some(Box::new(move |rgba, width, height| {
                if (0..width).contains(&(x as u32)) && (0..height).contains(&(y as u32)) {
                    let at = ((y as u32 * width + x as u32) * 4) as usize;
                    rgba[at..at + 4].copy_from_slice(&color);
                }
            }))
        });
    }
}

fn merged_scene(budget: CatchUpBudget) -> Scene {
    let mut scene = Scene::new(budget);
    scene.cg("A", "a.png", 10);
    scene.cg("B", "b.png", 20);
    scene.merge("A", "B");
    scene.publish_merged_pair();
    scene
}

fn draw(target: &LayerId, x: i64) -> TextDraw {
    TextDraw {
        target: target.clone(),
        bytes: vec![b'A'],
        x,
        y: 0,
        style: yu_gfx::text::TextStyle::default(),
        set: 0,
        bno: None,
        image: None,
    }
}

#[test]
fn merged_asset_layers_catch_up_to_processed_pixels() {
    let scene = merged_scene(CatchUpBudget::default());
    assert!(
        !scene.state.images().is_empty(),
        "the merge must stay in the replay log"
    );
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    assert_eq!(
        scene.pixels("A"),
        None,
        "a layer without pending processing keeps its existing path"
    );
    let stats = scene.state.catch_up_stats();
    assert_eq!(stats.attempts, 1);
    assert_eq!(stats.pixel_ops, 1);
    assert!(stats.fallbacks.iter().all(|&n| n == 0), "{stats:?}");
}

#[test]
fn catch_up_feeds_cginfo_onmouse_and_color() {
    let mut scene = merged_scene(CatchUpBudget::default());
    scene.state.set_pointer(0, 0);
    let b = Value::Str(b"B".to_vec());
    let rgb = i64::from(MERGED[2]) | (i64::from(MERGED[1]) << 8) | (i64::from(MERGED[0]) << 16);
    let onmouse = scene
        .state
        .query_info_with(
            "CGINFO",
            &[
                scene.arg("CGINFO", "ID", b.clone()),
                scene.arg("CGINFO", "ONMOUSE", Value::Int(1)),
            ],
            Some(&mut NoSampler),
        )
        .unwrap();
    assert_eq!(onmouse, Value::Int(rgb));
    let color = scene
        .state
        .query_info_with(
            "CGINFO",
            &[
                scene.arg("CGINFO", "ID", b),
                scene.arg("CGINFO", "COLOR", Value::Int(1)),
                scene.arg("CGINFO", "SET", Value::Int(0)),
                scene.arg("CGINFO", "SET2", Value::Int(0)),
            ],
            Some(&mut NoSampler),
        )
        .unwrap();
    assert_eq!(color, Value::Int(rgb));
    assert_eq!(
        scene.state.catch_up_stats().image_cache_hits,
        1,
        "both queries share the image entry"
    );
}

#[test]
fn image_cache_hit_skips_the_replay() {
    let scene = merged_scene(CatchUpBudget::default());
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let before = scene.state.catch_up_stats();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let after = scene.state.catch_up_stats();
    assert_eq!(after.image_cache_hits, before.image_cache_hits + 1);
    assert_eq!(after.pixel_ops, before.pixel_ops, "a hit must not replay ops");
}

#[test]
fn text_change_repaints_text_on_the_cached_image() {
    let mut scene = merged_scene(CatchUpBudget::default());
    scene.install_solid_text_painter([0, 255, 0, 255]);
    let b = layer_id("B");
    scene.state.push_text_draw(&b, draw(&b, 0));
    assert_eq!(scene.pixels("B").as_deref(), Some([0, 255, 0, 255].as_slice()));
    let first = scene.state.catch_up_stats();
    assert_eq!(first.image_cache_hits, 0);
    assert_eq!(first.text_cache_hits, 0);

    scene.state.push_text_draw(&b, draw(&b, 1));
    assert_eq!(scene.pixels("B").as_deref(), Some([0, 255, 0, 255].as_slice()));
    let second = scene.state.catch_up_stats();
    assert_eq!(
        second.image_cache_hits, 1,
        "the image entry is reused for the new text revision"
    );
    assert_eq!(
        second.pixel_ops, first.pixel_ops,
        "text changes must not replay image ops"
    );
    assert_eq!(second.text_cache_hits, 0, "the new text revision is painted once");

    assert_eq!(scene.pixels("B").as_deref(), Some([0, 255, 0, 255].as_slice()));
    assert_eq!(scene.state.catch_up_stats().text_cache_hits, 1);
}

fn glyph_frame(layer: &str, steps: usize, first_step: usize) -> yu_model::text::TextFrame {
    yu_model::text::TextFrame {
        layer_id: layer.as_bytes().to_vec(),
        output_mode: 0,
        page_clear_seq: 0,
        cursor_x: 0,
        cursor_y: 0,
        click: false,
        bytes: vec![b'A'; steps],
        flags: Vec::new(),
        font: yu_model::text::TextFontState::default(),
        first_step,
        total_steps: steps,
        steps: (0..steps)
            .map(|index| {
                yu_model::text::TextStep::Glyph(yu_model::text::TextGlyphDraw {
                    bytes: smallvec::SmallVec::from_slice(b"A"),
                    full: true,
                    x: index as i64,
                    y: 0,
                    width: 1,
                    height: 1,
                    style: yu_model::text::TextGlyphStyle::default(),
                    draw_mode: 0,
                    bno: 1,
                })
            })
            .collect(),
    }
}

#[test]
fn auto_text_reveal_repaints_only_the_text_layer() {
    let mut scene = merged_scene(CatchUpBudget::default());
    scene.install_solid_text_painter([0, 255, 0, 255]);
    scene.state.apply_text_frame(&glyph_frame("B", 1, 0));
    assert_eq!(scene.pixels("B").as_deref(), Some([0, 255, 0, 255].as_slice()));
    let after_first = scene.state.catch_up_stats();

    scene.state.apply_text_frame(&glyph_frame("B", 2, 1));
    assert_eq!(scene.pixels("B").as_deref(), Some([0, 255, 0, 255].as_slice()));
    let after_second = scene.state.catch_up_stats();
    assert_eq!(after_second.image_cache_hits, after_first.image_cache_hits + 1);
    assert_eq!(after_second.pixel_ops, after_first.pixel_ops);
    assert_eq!(after_second.text_cache_hits, after_first.text_cache_hits);
}

#[test]
fn canvas_budget_falls_back_with_a_diagnostic() {
    let budget = CatchUpBudget {
        max_canvas_pixels: 3,
        ..CatchUpBudget::default()
    };
    let mut scene = Scene::new(budget);
    scene.cg("A", "a.png", 10);
    scene.cg("B", "b.png", 20);
    scene.merge("A", "B");
    scene.publish(b"a.png", &HALF_RED);
    scene.publish_sized(b"b.png", &[0, 0, 255, 255].repeat(4), 2, 2);
    assert_eq!(scene.pixels("B"), None);
    assert_eq!(scene.fallbacks(FallbackReason::CanvasBudget), 1);
    scene.flush();
    let diags = scene.state.diagnostics();
    assert!(
        diags
            .iter()
            .any(|d| d.code == "gfx.catchup.fallback" && d.detail.contains("canvas_budget")),
        "{diags:?}"
    );
    scene.flush();
    assert_eq!(scene.pixels("B"), None);
    scene.flush();
    assert_eq!(
        scene
            .state
            .diagnostics()
            .iter()
            .filter(|d| d.code == "gfx.catchup.fallback")
            .count(),
        1,
        "the same reason is reported once per layer"
    );
}

#[test]
fn pixel_op_budget_accumulates_across_layers() {
    let budget = CatchUpBudget {
        max_pixel_ops: 1,
        ..CatchUpBudget::default()
    };
    let mut scene = Scene::new(budget);
    scene.cg("A", "a.png", 10);
    scene.cg("B", "b.png", 20);
    scene.paint("A", 0xff00_ff00);
    scene.merge("A", "B");
    scene.publish_merged_pair();
    assert_eq!(scene.pixels("B"), None);
    assert_eq!(scene.fallbacks(FallbackReason::PixelOpBudget), 1);
}

#[test]
fn recursion_depth_budget_falls_back() {
    let mut scene = Scene::new(CatchUpBudget::default());
    for index in 0..6 {
        scene.cg(&format!("L{index}"), "a.png", 10 + index);
    }
    for index in 1..6 {
        scene.merge(&format!("L{}", index - 1), &format!("L{index}"));
    }
    scene.publish(b"a.png", &[255, 255, 255, 255]);
    assert_eq!(scene.pixels("L4").as_deref(), Some([255, 255, 255, 255].as_slice()));
    assert_eq!(scene.pixels("L5"), None);
    assert_eq!(scene.fallbacks(FallbackReason::Depth), 1);
}

#[test]
fn swap_and_cg_file_reset_change_the_token() {
    let mut scene = merged_scene(CatchUpBudget::default());
    assert_eq!(scene.pixels("A"), None, "the plain upper layer has nothing pending");
    scene.call(
        1,
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"A".to_vec())),
            scene.arg("CGACT", "ID2", Value::Str(b"B".to_vec())),
            scene.arg("CGACT", "SWAP2", Value::Int(1)),
        ],
    );
    assert_eq!(
        scene.pixels("A").as_deref(),
        Some(MERGED.as_slice()),
        "the merged history followed the identity"
    );
    assert_eq!(
        scene.pixels("B"),
        None,
        "the plain half-transparent paint followed the identity"
    );

    scene.publish(b"c.png", &[0, 255, 0, 255]);
    scene.cg("A", "c.png", 10);
    assert_eq!(scene.pixels("A"), None, "a reset layer has nothing pending");
}

#[test]
fn screen_sources_freeze_at_command_time_through_the_store() {
    let mut scene = merged_scene(CatchUpBudget::default());
    scene.call(
        1,
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b":/W0".to_vec())),
            scene.arg("CGACT", "ID2", Value::Str(b"S".to_vec())),
            scene.arg("CGACT", "COPY2", Value::Int(1)),
        ],
    );
    let copied = scene
        .state
        .surface_version(&layer_id("S"))
        .expect("frozen screen version");
    assert_eq!(copied.kind, yu_gfx::SurfaceCommandKind::Copy);
    assert_eq!(copied.canvas(), yu_gfx::SizeU32 { width: 8, height: 8 });
    let centre = copied.pixel(0, 0).expect("the 1x1 layers cover the origin");
    assert_eq!(
        &centre[..3],
        &[127, 0, 127],
        "the screen holds the merged B colour under A"
    );
    assert!(centre[3] > 0);
    assert_eq!(
        copied.pixel(1, 1),
        Some([0, 0, 0, 255]),
        "the rest of the canvas holds the screen clear colour"
    );
    assert_eq!(scene.fallbacks(FallbackReason::SnapshotSource), 0);
    assert!(
        scene.state.copies().iter().all(|copy| !copy.source.is_screen()),
        "the screen copy never reaches the replay log"
    );
    scene.paint("S", 0xff00_0000);
    assert_eq!(scene.pixels("S"), None);
    assert_eq!(
        scene
            .state
            .surface_version(&layer_id("S"))
            .and_then(|version| version.pixel(0, 0)),
        Some([0, 0, 0, 255]),
        "a later paint on the frozen copy lands in its own version"
    );
}

#[test]
fn ops_without_a_catch_up_kernel_fall_back() {
    let mut scene = Scene::new(CatchUpBudget::default());
    scene.cg("A", "a.png", 10);
    scene.cg("B", "b.png", 20);
    scene.publish_merged_pair();
    let (a, b) = (layer_id("A"), layer_id("B"));
    scene.state.push_image_log(yu_gfx::ImageOp {
        seq: 1,
        source: a,
        source2: Some(b.clone()),
        source3: None,
        target: Some(b),
        source_texture: None,
        target_base: None,
        texts: Vec::new(),
        texts_signature: 0,
        action: yu_gfx::ImageAction::Other("transition"),
        set: Some(yu_gfx::layer::EngineValue::Int(128)),
        set2: None,
        set_str: None,
        sx: None,
        sy: None,
        x: None,
        y: None,
        x2: None,
        y2: None,
        region_from_fixed: false,
        alpha_aware: false,
        source_alpha: 256,
        target_alpha: 256,
        resize_base: None,
        status: yu_gfx::OpStatus::Executable,
    });
    assert_eq!(scene.pixels("B"), None);
    assert_eq!(scene.fallbacks(FallbackReason::NoKernel), 1);
}

#[test]
fn log_truncation_marks_history_lost() {
    let mut scene = Scene::new(CatchUpBudget::default());
    scene.cg("A", "a.png", 10);
    scene.cg("B", "b.png", 20);
    scene.merge("A", "B");
    scene.publish(b"b.png", &[0, 0, 255, 255]);
    for index in 0..yu_gfx::state::node::MAX_OP_LOG {
        scene.paint("A", 0xff00_0000 | index as i64);
    }
    assert!(
        scene.state.images().len() < yu_gfx::state::node::MAX_OP_LOG,
        "the log must have been truncated"
    );
    assert_eq!(scene.pixels("A"), None);
    assert_eq!(scene.fallbacks(FallbackReason::HistoryLost), 1);
    assert_eq!(scene.pixels("B"), None, "the merge left the log with the truncation");
    assert!(!scene.state.layer_needs_catch_up(&layer_id("B")));
}

#[test]
fn budget_is_host_overridable() {
    let mut scene = merged_scene(CatchUpBudget::default());
    scene.state.set_catch_up_budget(CatchUpBudget {
        max_canvas_pixels: 0,
        ..CatchUpBudget::default()
    });
    assert_eq!(scene.pixels("B"), None);
    assert_eq!(scene.fallbacks(FallbackReason::CanvasBudget), 1);
    scene.state.reset_catch_up_stats();
    assert_eq!(scene.state.catch_up_stats().attempts, 0);
}

#[test]
fn screen_sources_materialize_text_bearing_children() {
    let mut scene = merged_scene(CatchUpBudget::default());
    scene.install_solid_text_painter([0, 255, 0, 255]);
    let b = layer_id("B");
    scene.state.push_text_draw(&b, draw(&b, 0));
    scene.call(
        1,
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b":/W0".to_vec())),
            scene.arg("CGACT", "ID2", Value::Str(b"S".to_vec())),
            scene.arg("CGACT", "COPY2", Value::Int(1)),
        ],
    );
    let copied = scene
        .state
        .surface_version(&layer_id("S"))
        .expect("frozen screen version");
    let origin = copied.pixel(0, 0).expect("B covers the origin");
    assert_eq!(
        &origin[..3],
        &[0, 255, 0],
        "the text on the top layer B is part of the frozen screen"
    );
    assert!(origin[3] > 0);
    assert_eq!(scene.fallbacks(FallbackReason::SnapshotSource), 0);
}
