use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use smallvec::SmallVec;
use yu_gfx::CopySource;
use yu_gfx::FreezeRefusal;
use yu_gfx::FrozenAsset;
use yu_gfx::FrozenSurface;
use yu_gfx::LayerId;
use yu_gfx::SizeU32;
use yu_gfx::SurfaceAuthority;
use yu_gfx::SurfaceCommand;
use yu_gfx::SurfaceCommandKind;
use yu_gfx::SurfaceOpClass;
use yu_gfx::SurfaceSink;
use yu_gfx::SurfaceSource;
use yu_gfx::TextureRef;
use yu_gfx::frame::Viewport;
use yu_gfx::op::CopyKind;
use yu_gfx::op::CopyRegion;
use yu_gfx::path::normalize;
use yu_gfx::state::CopyOffsetPair;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::surface::Paint;
use yu_gfx::surface::ResidentAssets;
use yu_gfx::surface::Texture;
use yu_gfx::surface::cgact_filter::CgactFilterOp;
use yu_gfx::surface::command::SurfaceOp;
use yu_gfx::surface::merge::Blend;
use yu_gfx::surface::session::GpuSurface;
use yu_gfx::surface::session::SurfaceInput;
use yu_gfx::surface::session::SurfaceOutcome;
use yu_gfx::surface::version::SurfaceVersionId;
use yu_gfx::surface::version::gpu_surface;
use yu_gfx::table::ParamTable;
use yu_gfx::text::TextDraw;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

use crate::support::add;

const MERGED: [u8; 4] = [127, 0, 127, 255];

const HALF_RED: [u8; 4] = [255, 0, 0, 128];

const BLUE: [u8; 4] = [0, 0, 255, 255];

const PAINT_SET: i64 = 0xff00_00ff;

const PAINT_RGBA: [u8; 4] = [0, 0, 255, 255];

fn sources(source: SurfaceSource) -> SmallVec<[SurfaceSource; 2]> {
    let mut sources = SmallVec::new();
    sources.push(source);
    sources
}

struct Scene {
    state: GfxState,
    assets: ResidentAssets,
    keepalive: Vec<Rc<Texture>>,
    table: ParamTable,
}

fn layer_id(name: &str) -> LayerId {
    normalize(name.as_bytes(), None, false).path
}

fn table() -> ParamTable {
    let command = |name: &str, args: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: args.len() as u8,
        args: args
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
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
                        "SET",
                        "X",
                        "Y",
                        "X2",
                        "Y2",
                        "SX",
                        "SY",
                        "MERGE",
                        "RECTPAINT3",
                        "SIZE2",
                        "TRIM",
                        "COPY2",
                        "SWAP2",
                        "TEXT",
                        "SETSTR",
                        "SET2",
                        "ID3",
                        "ID4",
                        "TRANSITION",
                        "TRANSITION2",
                    ],
                ),
                command("CGEND", &["ID"]),
                command("CGINFO", &["ID", "ONMOUSE", "ONMOUSE2", "COLOR", "SET", "SET2"]),
                command("YMV", &["ID", "FILE", "FRAME"]),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

impl Scene {
    fn new() -> Self {
        let table = table();
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(8, 8)));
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

    fn call(&mut self, name: &str, args: Vec<ArgValue>) {
        self.state.on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: name.into(),
            args,
            script: None,
            pc: None,
        });
    }

    fn cg(&mut self, name: &str, file: &str, z: i64) {
        self.call(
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
            "CGACT",
            vec![
                self.arg("CGACT", "ID", Value::Str(target.as_bytes().to_vec())),
                self.arg("CGACT", "RECTPAINT3", Value::Int(1)),
                self.arg("CGACT", "SET", Value::Int(color)),
            ],
        );
    }

    fn copy2(&mut self, source: &str, dest: &str) {
        self.state.cgact_copy(
            CopyKind::Copy2,
            &layer_id(source),
            &layer_id(dest),
            CopyOffsetPair {
                x: None,
                y: None,
                x2: None,
                y2: None,
            },
        );
    }

    fn swap(&mut self, a: &str, b: &str) {
        self.call(
            "CGACT",
            vec![
                self.arg("CGACT", "ID", Value::Str(a.as_bytes().to_vec())),
                self.arg("CGACT", "ID2", Value::Str(b.as_bytes().to_vec())),
                self.arg("CGACT", "SWAP2", Value::Int(1)),
            ],
        );
    }

    fn publish(&mut self, key: &[u8], rgba: &[u8]) {
        self.publish_sized(key, rgba, 1, 1);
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

    fn merged_scene(&mut self) {
        self.cg("A", "a.png", 10);
        self.cg("B", "b.png", 20);
        self.merge("A", "B");
        self.publish(b"a.png", &HALF_RED);
        self.publish(b"b.png", &BLUE);
    }

    fn pixels(&mut self, name: &str) -> Option<Vec<u8>> {
        self.state
            .processed_layer_pixels(&layer_id(name))
            .map(|texture| texture.rgba.clone())
    }

    fn version_pixels(&self, name: &str) -> Option<Vec<u8>> {
        self.state
            .surface_version(&layer_id(name))
            .map(|version| version.pixels().rgba.clone())
    }

    fn flush(&mut self) {
        self.state.on_event(&VmEvent::FrameEnd { frame: 1 });
    }

    fn ops(&self) -> Vec<(String, SurfaceOp)> {
        self.state
            .surface_commands()
            .into_iter()
            .map(|c| (String::from_utf8_lossy(c.target.layer.as_bytes()).into_owned(), c.op))
            .collect()
    }

    fn commands(&self) -> Vec<(SurfaceCommandKind, String, Option<SurfaceSource>)> {
        self.state
            .surface_commands()
            .into_iter()
            .map(|c| {
                (
                    c.op.kind(),
                    String::from_utf8_lossy(c.target.layer.as_bytes()).into_owned(),
                    c.sources.first().cloned(),
                )
            })
            .collect()
    }
}

struct NoSampler;

impl yu_gfx::state::frame::TextureSampler for NoSampler {
    fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
        None
    }

    fn sample(&mut self, _: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
        None
    }
}

struct Recorder {
    seen: Rc<RefCell<Vec<SurfaceCommand>>>,
}

impl SurfaceSink for Recorder {
    fn execute(&mut self, _: &SurfaceCommand, _: &[SurfaceInput]) -> SurfaceOutcome {
        SurfaceOutcome::Cpu
    }

    fn published(&mut self, command: &SurfaceCommand) {
        self.seen.borrow_mut().push(command.clone());
    }

    fn flush(&mut self) -> bool {
        true
    }
}

#[test]
fn legacy_layer_materializes_once_and_reads_hit_the_version() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.state.surface_authority(&layer_id("B")), SurfaceAuthority::Legacy);
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let stats = scene.state.surface_stats();
    assert_eq!(stats.versions_created, 1);
    assert_eq!(stats.resident_layers, 1);
    assert_eq!(stats.pinned_bytes, 4);
    assert_eq!(
        scene.state.surface_authority(&layer_id("B")),
        SurfaceAuthority::Resident
    );
    let version = scene.state.surface_version(&layer_id("B")).expect("installed version");
    assert_eq!(
        version.kind,
        SurfaceCommandKind::Merge,
        "the deferred merge runs at the read"
    );
    assert_eq!(version.canvas(), SizeU32 { width: 1, height: 1 });
    assert_eq!(version.pixels().rgba, MERGED);
    assert!(version.snapshot.is_some(), "the merged version backs the layer texture");

    let before = scene.state.catch_up_stats();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let after = scene.state.catch_up_stats();
    assert_eq!(after.image_cache_hits, before.image_cache_hits + 1);
    assert_eq!(scene.state.surface_stats().versions_created, 1);
}

#[test]
fn resident_write_publishes_a_new_version_and_retires_the_replay_log() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene.state.surface_version(&layer_id("B")).expect("installed version");

    scene.paint("B", PAINT_SET);
    assert_eq!(scene.version_pixels("B").as_deref(), Some(PAINT_RGBA.as_slice()));
    assert!(!scene.state.layer_needs_catch_up(&layer_id("B")));
    assert_eq!(scene.pixels("B").as_deref(), Some(PAINT_RGBA.as_slice()));
    assert_eq!(
        scene
            .state
            .layer_surface(&layer_id("B"))
            .map(|surface: FrozenSurface| surface.to_texture().rgba),
        Some(PAINT_RGBA.to_vec())
    );
    let painted = scene.state.surface_version(&layer_id("B")).expect("published version");
    assert_eq!(painted.kind, SurfaceCommandKind::Paint);
    assert_ne!(painted.id, installed.id);
    assert!(painted.seq >= installed.seq);
    assert_eq!(
        painted.sources,
        sources(SurfaceSource::Version(installed.id)),
        "the paint reads the version that was current when the command ran"
    );
    assert_eq!(installed.pixels().rgba, MERGED, "the old reader keeps its pixels");
    assert!(
        painted.snapshot.is_some(),
        "the published version is bound to the layer texture"
    );

    let stats = scene.state.surface_stats();
    assert_eq!(stats.versions_created, 2);
    assert_eq!(stats.resident_layers, 1);
    assert_eq!(stats.installed_bytes, 0, "the publish replaced the installed version");
}

#[test]
fn copy_freezes_the_source_version_and_later_writes_leave_it_alone() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene.state.surface_version(&layer_id("B")).expect("installed version");

    scene.copy2("B", "C");
    let copied = scene.state.surface_version(&layer_id("C")).expect("copy version");
    assert_eq!(copied.kind, SurfaceCommandKind::Copy);
    assert_eq!(copied.sources, sources(SurfaceSource::Version(installed.id)));
    assert_eq!(copied.pixels().rgba, MERGED);

    scene.paint("B", PAINT_SET);
    assert_eq!(scene.version_pixels("B").as_deref(), Some(PAINT_RGBA.as_slice()));
    assert_eq!(copied.pixels().rgba, MERGED, "the copy is an independent version");
    assert_eq!(scene.version_pixels("C").as_deref(), Some(MERGED.as_slice()));
    let stats = scene.state.surface_stats();
    assert_eq!(stats.pinned_bytes, 4, "the copy pins the merged pixels for the layer");
    assert_eq!(stats.installed_bytes, 0);
}

#[test]
fn hidden_layer_commands_still_publish_versions() {
    let mut scene = Scene::new();
    scene.merged_scene();
    let b = layer_id("B");
    Rc::make_mut(&mut scene.state.nodes.get_mut(&b).unwrap().layer).visible = false;
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    scene.paint("B", PAINT_SET);
    assert_eq!(scene.version_pixels("B").as_deref(), Some(PAINT_RGBA.as_slice()));
}

#[test]
fn file_reset_and_load_bump_the_epoch() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene.state.surface_version(&layer_id("B")).expect("installed version");
    assert_eq!(installed.key.epoch, 0);

    scene.publish(b"c.png", &[0, 255, 0, 255]);
    scene.cg("B", "c.png", 20);
    assert_eq!(scene.state.surface_version(&layer_id("B")), None);
    assert_eq!(scene.state.surface_authority(&layer_id("B")), SurfaceAuthority::Legacy);

    scene.merge("A", "B");
    let republished = scene
        .state
        .surface_version(&layer_id("B"))
        .expect("republished version");
    assert_eq!(republished.key.epoch, 1);
    assert_eq!(republished.kind, SurfaceCommandKind::Merge);
    assert_ne!(
        republished.pixels().rgba,
        [0, 255, 0, 255],
        "the merge landed in the new epoch"
    );

    assert!(
        scene
            .state
            .set_layer_asset(&layer_id("B"), b"d.png".to_vec(), SizeU32 { width: 1, height: 1 })
    );
    assert_eq!(scene.state.surface_version(&layer_id("B")), None);
    assert_eq!(scene.state.surface_authority(&layer_id("B")), SurfaceAuthority::Legacy);
}

#[test]
fn swap_moves_the_slot_with_the_layer_identity() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    assert_eq!(scene.state.surface_version(&layer_id("A")), None);
    scene.swap("A", "B");
    assert_eq!(scene.version_pixels("A").as_deref(), Some(MERGED.as_slice()));
    assert_eq!(scene.state.surface_version(&layer_id("B")), None);
    assert_eq!(
        scene.state.surface_authority(&layer_id("A")),
        SurfaceAuthority::Resident
    );
}

#[test]
fn swap_keeps_both_resident_versions_through_frame_end() {
    let mut scene = Scene::new();
    scene.cg("A", "a.png", 10);
    scene.cg("B", "b.png", 20);
    scene.publish(b"a.png", &HALF_RED);
    scene.publish(b"b.png", &BLUE);
    scene.paint("A", PAINT_SET);
    scene.paint("B", 0xff00_ff00);
    let painted_a = scene
        .state
        .surface_version(&layer_id("A"))
        .expect("A published a version");
    let painted_b = scene
        .state
        .surface_version(&layer_id("B"))
        .expect("B published a version");
    scene.swap("A", "B");
    scene.flush();
    assert_eq!(
        scene.state.surface_version(&layer_id("A")).map(|v| v.id),
        Some(painted_b.id),
        "A keeps B's version through FrameEnd"
    );
    assert_eq!(
        scene.state.surface_version(&layer_id("B")).map(|v| v.id),
        Some(painted_a.id),
        "B keeps A's version through FrameEnd"
    );
    assert_eq!(
        scene.state.surface_authority(&layer_id("A")),
        SurfaceAuthority::Resident
    );
    assert_eq!(
        scene.state.surface_authority(&layer_id("B")),
        SurfaceAuthority::Resident
    );
    assert_eq!(scene.version_pixels("A").as_deref(), Some([0, 255, 0, 255].as_slice()));
    assert_eq!(scene.version_pixels("B").as_deref(), Some(PAINT_RGBA.as_slice()));

    scene.state.on_event(&VmEvent::FrameStart { frame: 2 });
    scene.paint("A", 0xff00_ffff);
    let edited = scene
        .state
        .surface_version(&layer_id("A"))
        .expect("A publishes a new version");
    assert_eq!(
        edited.sources.as_slice(),
        [SurfaceSource::Version(painted_b.id)],
        "the edit chains from the swapped version"
    );
    assert_eq!(scene.pixels("A").as_deref(), Some([0, 255, 255, 255].as_slice()));
    assert_eq!(
        scene.state.surface_version(&layer_id("B")).map(|v| v.id),
        Some(painted_a.id),
        "B is untouched"
    );
}

#[test]
fn frame_end_retires_versions_that_no_longer_back_the_layer() {
    let mut scene = Scene::new();
    scene.cg("A", "a.png", 10);
    scene.publish(b"a.png", &HALF_RED);
    scene.paint("A", PAINT_SET);
    let painted = scene.state.surface_version(&layer_id("A")).expect("published version");
    assert!(painted.snapshot.is_some());

    scene.state.push_text_draw(
        &layer_id("A"),
        TextDraw {
            target: layer_id("A"),
            bytes: vec![b'A'],
            x: 0,
            y: 0,
            style: yu_gfx::text::TextStyle::default(),
            set: 0,
            bno: None,
            image: None,
        },
    );
    scene.copy2(":/W0", "A");
    assert_eq!(
        scene.state.surface_version(&layer_id("A")).map(|v| v.id),
        Some(painted.id),
        "a screen with a child whose text cannot be painted defers the copy"
    );
    assert!(
        scene
            .state
            .diagnostics()
            .iter()
            .any(|diag| diag.detail.contains("was not frozen: child_text_unpaintable")),
        "{:?}",
        scene.state.diagnostics()
    );
    scene.flush();
    assert_eq!(
        scene.state.surface_version(&layer_id("A")).map(|v| v.id),
        Some(painted.id),
        "the painted version still backs the layer"
    );
}

#[test]
fn sink_sees_command_order_and_ticks_flush() {
    let mut scene = Scene::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    scene
        .state
        .set_surface_sink(Box::new(Recorder { seen: Rc::clone(&seen) }));
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene.state.surface_version(&layer_id("B")).expect("installed version");
    scene.copy2("B", "C");
    scene.paint("B", PAINT_SET);
    let name = |name: &str| String::from_utf8_lossy(layer_id(name).as_bytes()).into_owned();
    let expected = vec![
        (
            SurfaceCommandKind::Merge,
            name("B"),
            Some(SurfaceSource::Texture(TextureRef::Asset(std::sync::Arc::from(
                &b"b.png"[..],
            )))),
        ),
        (
            SurfaceCommandKind::Copy,
            name("C"),
            Some(SurfaceSource::Version(installed.id)),
        ),
        (
            SurfaceCommandKind::Paint,
            name("B"),
            Some(SurfaceSource::Version(installed.id)),
        ),
    ];
    assert_eq!(scene.commands(), expected);
    assert_eq!(seen.borrow().len(), 3, "the sink observed every command");
    assert_eq!(
        seen.borrow()[2].result,
        scene.state.surface_version(&layer_id("B")).unwrap().id
    );
    assert_eq!(scene.state.surface_stats().flushes, 0);
    scene.flush();
    assert_eq!(scene.state.surface_stats().flushes, 1);
    scene.state.on_event(&VmEvent::FrameStart { frame: 2 });
    assert!(scene.state.surface_commands().is_empty(), "the journal is per tick");
    assert_eq!(scene.state.surface_stats().commands, 3, "the counter is cumulative");
}

#[test]
fn surface_stats_break_versions_down_by_kind_and_copy_source() {
    let mut scene = Scene::new();
    scene.state.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::new(Cell::new(0)),
        failing: Rc::new(Cell::new(false)),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    scene.merged_scene();
    scene.state.on_event(&VmEvent::FrameStart { frame: 2 });
    scene.copy2("A", "E");
    scene.copy2("B", "C");
    scene.copy2(":/W0", "D");
    scene.copy2("absent", "G");
    scene.paint("B", PAINT_SET);
    let stats = scene.state.surface_stats();
    let index = |kind: SurfaceCommandKind| kind.index();
    assert_eq!(stats.kind_calls[index(SurfaceCommandKind::Merge)], 1);
    assert_eq!(
        stats.kind_calls[index(SurfaceCommandKind::Copy)],
        3,
        "the copy with a missing source publishes no version"
    );
    assert_eq!(stats.kind_calls[index(SurfaceCommandKind::Paint)], 1);
    assert_eq!(stats.kind_calls[index(SurfaceCommandKind::Scale)], 0);
    assert_eq!(
        stats.kind_calls.iter().sum::<u64>(),
        stats.versions_created,
        "every published version is counted under exactly one kind"
    );
    assert_eq!(
        stats.kind_gpu[index(SurfaceCommandKind::Paint)],
        1,
        "the sink took the repaint"
    );
    assert_eq!(
        stats.kind_gpu[index(SurfaceCommandKind::Merge)],
        0,
        "merge ran on the cpu kernel"
    );
    assert_eq!(stats.kind_gpu[index(SurfaceCommandKind::Copy)], 0);
    assert_eq!(
        stats.kind_us.iter().sum::<u64>(),
        stats.apply_us,
        "the per-kind timings partition the total apply time"
    );
    assert_eq!(
        stats.kind_kernel_ns.iter().sum::<u64>(),
        stats.kernel_ns,
        "the per-kind kernel timings partition the total kernel time"
    );
    assert!(
        stats.kind_kernel_ns[index(SurfaceCommandKind::Merge)] > 0,
        "the merge kernel ran on the cpu"
    );
    assert_eq!(
        stats.kind_kernel_ns[index(SurfaceCommandKind::Paint)],
        0,
        "the paint ran on the sink"
    );
    assert_eq!(stats.op_calls[SurfaceOpClass::Merge.index()], 1);
    assert_eq!(stats.op_calls[SurfaceOpClass::Copy.index()], 3);
    assert_eq!(
        stats.op_calls[SurfaceOpClass::Repaint.index()],
        1,
        "the repaint is told apart from text"
    );
    assert_eq!(
        stats.op_gpu[SurfaceOpClass::Repaint.index()],
        1,
        "and it ran on the sink"
    );
    assert_eq!(
        stats.op_gpu[SurfaceOpClass::Merge.index()],
        0,
        "while the merge kernel stayed on the cpu"
    );
    assert_eq!(stats.op_calls[SurfaceOpClass::Text.index()], 0);
    let scanned: usize = scene
        .state
        .surface_table()
        .into_iter()
        .filter_map(|entry| entry.version)
        .filter(|version| version.snapshot.is_none())
        .map(|version| match &*version.content {
            yu_gfx::FrozenSurface::Asset(_) => {
                let canvas = version.canvas();
                canvas.width as usize * canvas.height as usize * 4
            }

            yu_gfx::FrozenSurface::Fill(_) => 0,
        })
        .sum();
    assert_eq!(
        stats.installed_bytes, scanned,
        "the running total matches a scan of the table"
    );
    assert_eq!(
        stats.freeze_refusals.iter().sum::<u64>(),
        0,
        "every screen copy above froze"
    );

    let copy = |source: CopySource| stats.copy_sources[source.index()];
    assert_eq!(copy(CopySource::Root), 1, ":/W0/ is the main set");
    assert_eq!(
        copy(CopySource::Group),
        0,
        "no group other than the main set was copied"
    );
    assert_eq!(copy(CopySource::Layer), 1, "A still shows its asset");
    assert_eq!(copy(CopySource::Snapshot), 1, "the merged B shows its snapshot");
    assert_eq!(
        stats.copy_sources.iter().sum::<u64>(),
        4,
        "deferred retries of the same copy are not counted twice"
    );
    assert_eq!(copy(CopySource::Missing), 1);

    Rc::make_mut(&mut scene.state.nodes.get_mut(&layer_id("A")).expect("layer").layer)
        .transform
        .x = 0.5;
    scene.copy2(":/W0", "H");
    let stats = scene.state.surface_stats();
    assert_eq!(stats.freeze_refusals[FreezeRefusal::ChildNotExecutable.index()], 1);
    assert_eq!(
        stats.copy_sources[CopySource::Root.index()],
        2,
        "the refused copy still counts as an issued command"
    );
    assert!(
        scene
            .state
            .diagnostics()
            .iter()
            .any(|diag| diag.detail.contains("was not frozen: child_not_executable")),
        "{:?}",
        scene.state.diagnostics()
    );
    assert_eq!(scene.state.pending_op_count(), 1, "a moving condition keeps retrying");
    scene.state.retry_pending_ops();
    assert_eq!(scene.state.pending_op_count(), 1, "and again after the retry");

    Rc::make_mut(&mut scene.state.nodes.get_mut(&layer_id("A")).expect("layer").layer)
        .transform
        .x = 0.0;
    scene.state.retry_pending_ops();
    assert_eq!(
        scene.state.pending_op_count(),
        0,
        "the copy ran once the child became executable"
    );

    add(&mut scene.state, "PLAIN", 256, 5);
    add(&mut scene.state, "PLAIN/CHILD", 256, 6);
    scene.copy2(":/W0", "P");
    let stats = scene.state.surface_stats();
    assert_eq!(stats.freeze_refusals[FreezeRefusal::NestedNonGroup.index()], 1);
    assert_eq!(scene.state.pending_op_count(), 0, "a structural refusal is not retried");
    let diags = scene.state.diagnostics();
    let diag = diags
        .iter()
        .find(|diag| diag.detail.contains("cannot be frozen: nested_non_group"))
        .expect("the refusal is reported");
    assert_eq!(diag.severity, "Unimplemented");
}

#[test]
fn cow_bytes_count_shared_storage_replaced_by_a_publish() {
    let mut scene = Scene::new();
    scene.cg("A", "a.png", 10);
    scene.publish(b"a.png", &HALF_RED);
    scene.copy2("A", "C");
    assert_eq!(scene.state.surface_stats().cow_bytes, 0);
    scene.paint("C", PAINT_SET);
    assert_eq!(scene.state.surface_stats().cow_bytes, 4);
    assert_eq!(scene.version_pixels("C").as_deref(), Some(PAINT_RGBA.as_slice()));
    assert_eq!(
        scene
            .state
            .layer_surface(&layer_id("A"))
            .map(|surface: FrozenSurface| surface.to_texture().rgba),
        Some(HALF_RED.to_vec()),
        "the source keeps its pixels"
    );
}

struct FakeGpuSink {
    readbacks: Rc<Cell<usize>>,
    failing: Rc<Cell<bool>>,
    executed: RefCell<Vec<(SurfaceOp, Option<SurfaceVersionId>)>>,
    produced: RefCell<Vec<(SurfaceVersionId, [u8; 4])>>,
    pending: RefCell<Option<([u8; 4], SizeU32)>>,
}

impl FakeGpuSink {
    const OUTPUT: [u8; 4] = [1, 2, 3, 4];
}

impl SurfaceSink for FakeGpuSink {
    fn execute(&mut self, command: &SurfaceCommand, input: &[SurfaceInput]) -> SurfaceOutcome {
        let SurfaceOp::Repaint { paint, region: None } = &command.op else {
            return SurfaceOutcome::Cpu;
        };
        let Paint::Color(rgba) = *paint else {
            return SurfaceOutcome::Cpu;
        };
        let [SurfaceInput::Surface(source)] = input else {
            return SurfaceOutcome::Cpu;
        };
        let canvas = source.canvas();
        self.executed.borrow_mut().push((
            command.op.clone(),
            command.sources.first().and_then(|s| match s {
                SurfaceSource::Version(id) => Some(*id),
                SurfaceSource::Texture(_) => None,
            }),
        ));
        self.pending.borrow_mut().replace((rgba, canvas));
        let readbacks = Rc::clone(&self.readbacks);
        let failing = Rc::clone(&self.failing);
        SurfaceOutcome::Gpu(GpuSurface {
            surface: Rc::new(gpu_surface(
                canvas,
                canvas,
                Rc::new(move || {
                    readbacks.set(readbacks.get() + 1);
                    if failing.get() {
                        return Err(
                            yu_diag::Diag::recoverable("gpu.fake.readback", yu_diag::Boundary::Platform)
                                .with_detail("injected"),
                        );
                    }
                    Ok(Rc::new(Texture {
                        width: 1,
                        height: 1,
                        rgba: FakeGpuSink::OUTPUT.to_vec(),
                    }))
                }),
            )),
            alpha_aware: Some(true),
        })
    }

    fn published(&mut self, command: &SurfaceCommand) {
        if let Some((rgba, _)) = self.pending.borrow_mut().take() {
            self.produced.borrow_mut().push((command.result, rgba));
        }
    }

    fn flush(&mut self) -> bool {
        true
    }
}

#[test]
fn gpu_sink_takes_over_a_paint_without_running_the_cpu_kernel() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene.state.surface_version(&layer_id("B")).expect("installed version");
    let readbacks = Rc::new(Cell::new(0));
    scene.state.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&readbacks),
        failing: Rc::new(Cell::new(false)),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));

    scene.paint("B", PAINT_SET);
    let version = scene.state.surface_version(&layer_id("B")).expect("gpu version");
    assert_eq!(version.kind, SurfaceCommandKind::Paint);
    assert_eq!(version.canvas(), SizeU32 { width: 1, height: 1 });
    assert_eq!(
        readbacks.get(),
        0,
        "nothing reads a gpu version back until a read point"
    );
    assert_eq!(
        scene.commands().last().map(|(_, _, source)| source.clone()),
        Some(Some(SurfaceSource::Version(installed.id))),
        "the gpu paint reads the installed version"
    );
    assert_eq!(
        scene.state.surface_version(&layer_id("B")).map(|v| v.sources.clone()),
        Some(sources(SurfaceSource::Version(installed.id)))
    );

    let surface = scene.state.layer_surface(&layer_id("B")).expect("lazy surface");
    assert_eq!(readbacks.get(), 0, "resolving the surface does not read back");
    assert_eq!(surface.to_texture().rgba, FakeGpuSink::OUTPUT);
    assert_eq!(readbacks.get(), 1, "the first pixel read flushes and reads back");
    assert_eq!(surface.pixel(0, 0), Some(FakeGpuSink::OUTPUT));
    assert_eq!(readbacks.get(), 1, "later reads hit the memoized pixels");
    assert_eq!(
        scene.version_pixels("B").as_deref(),
        Some(FakeGpuSink::OUTPUT.as_slice())
    );
    assert_eq!(readbacks.get(), 1);
}

#[test]
fn gpu_versions_feed_later_cpu_edits_queries_and_replay() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let readbacks = Rc::new(Cell::new(0));
    scene.state.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&readbacks),
        failing: Rc::new(Cell::new(false)),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    scene.paint("B", PAINT_SET);

    scene.state.set_pointer(0, 0);
    let onmouse = scene
        .state
        .query_info_with(
            "CGINFO",
            &[
                scene.arg("CGINFO", "ID", Value::Str(b"B".to_vec())),
                scene.arg("CGINFO", "ONMOUSE", Value::Int(1)),
            ],
            Some(&mut NoSampler),
        )
        .unwrap();
    let [b, g, r, _] = FakeGpuSink::OUTPUT;
    assert_eq!(
        onmouse,
        Value::Int(i64::from(r) | (i64::from(g) << 8) | (i64::from(b) << 16))
    );
    assert_eq!(readbacks.get(), 1, "the query reads the gpu version back once");

    scene.merge("A", "B");
    let merged = scene.state.surface_version(&layer_id("B")).expect("merged version");
    assert_eq!(
        merged.kind,
        SurfaceCommandKind::Merge,
        "a merge the sink declines runs on the cpu"
    );
    assert_eq!(
        merged.sources.len(),
        2,
        "the merge records the target and the upper layer"
    );
    let mut control = Scene::new();
    control.merged_scene();
    assert_eq!(control.pixels("B").as_deref(), Some(MERGED.as_slice()));
    control.paint("B", 0x0401_0203);
    assert_eq!(
        control.version_pixels("B").as_deref(),
        Some(FakeGpuSink::OUTPUT.as_slice())
    );
    control.merge("A", "B");
    let expected = control.version_pixels("B").expect("cpu reference merge");
    assert_eq!(
        merged.pixels().rgba,
        expected,
        "the cpu kernel read the gpu pixels back"
    );
    assert_eq!(readbacks.get(), 1, "both reads share the memoized readback");
}

#[test]
fn commands_record_every_op_class() {
    let mut scene = Scene::new();
    scene.cg("T", "t.png", 10);
    scene.publish_sized(b"t.png", &[0; 4].repeat(16), 4, 4);
    scene.paint("T", PAINT_SET);
    scene.merge("T", "T");
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"T".to_vec())),
            scene.arg("CGACT", "RECTPAINT3", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(PAINT_SET)),
            scene.arg("CGACT", "X", Value::Int(1)),
            scene.arg("CGACT", "Y", Value::Int(1)),
            scene.arg("CGACT", "X2", Value::Int(2)),
            scene.arg("CGACT", "Y2", Value::Int(2)),
        ],
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"T".to_vec())),
            scene.arg("CGACT", "SIZE2", Value::Int(1)),
            scene.arg("CGACT", "SX", Value::Int(8)),
            scene.arg("CGACT", "SY", Value::Int(8)),
        ],
    );
    scene.copy2("T", "C");
    scene.cg("R", "r.png", 30);
    scene.publish_sized(b"r.png", &[0; 4].repeat(16), 4, 4);
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "RECTPAINT3", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(PAINT_SET)),
            scene.arg("CGACT", "X", Value::Int(1)),
            scene.arg("CGACT", "Y", Value::Int(1)),
            scene.arg("CGACT", "X2", Value::Int(2)),
            scene.arg("CGACT", "Y2", Value::Int(2)),
        ],
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "SIZE2", Value::Int(1)),
            scene.arg("CGACT", "SX", Value::Int(8)),
            scene.arg("CGACT", "SY", Value::Int(8)),
        ],
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "TRIM", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(15)),
        ],
    );
    let name = |name: &str| String::from_utf8_lossy(layer_id(name).as_bytes()).into_owned();
    let ops = scene.ops();
    let painted = [0u8, 0, 255, 255];
    assert_eq!(
        ops,
        vec![
            (
                name("T"),
                SurfaceOp::Repaint {
                    paint: Paint::Color(painted),
                    region: None
                }
            ),
            (
                name("T"),
                SurfaceOp::Merge(Blend {
                    second: false,
                    offset: (0, 0),
                    src_alpha: 256,
                    dst_alpha: 256,
                })
            ),
            (
                name("T"),
                SurfaceOp::Filter {
                    region: Some((1, 1, 2, 2)),
                    op: CgactFilterOp::RectPaint3(PAINT_SET),
                }
            ),
            (
                name("T"),
                SurfaceOp::Scale {
                    size: SizeU32 { width: 8, height: 8 },
                    linear: true,
                    region: None,
                }
            ),
            (
                name("C"),
                SurfaceOp::Copy {
                    region: CopyRegion::Full,
                    display: SizeU32 { width: 8, height: 8 },
                }
            ),
            (
                name("R"),
                SurfaceOp::Filter {
                    region: Some((1, 1, 2, 2)),
                    op: CgactFilterOp::RectPaint3(PAINT_SET),
                }
            ),
            (
                name("R"),
                SurfaceOp::Scale {
                    size: SizeU32 { width: 8, height: 8 },
                    linear: true,
                    region: None,
                }
            ),
            (
                name("R"),
                SurfaceOp::Filter {
                    region: None,
                    op: CgactFilterOp::Trim(15),
                }
            ),
        ]
    );
    let trimmed = scene.state.surface_version(&layer_id("R")).expect("trimmed version");
    assert_eq!(trimmed.canvas(), SizeU32 { width: 6, height: 6 });
    assert_eq!(
        scene.state.layer_surface_size(&layer_id("R")),
        Some(SizeU32 { width: 6, height: 6 }),
        "TRIM installs the trimmed size before the command returns"
    );
}

#[test]
fn trim_materializes_a_legacy_layer_before_it_crops() {
    let mut scene = Scene::new();
    scene.cg("A", "a.png", 10);
    scene.cg("R", "r.png", 30);
    scene.merge("A", "R");
    scene.publish(b"a.png", &HALF_RED);
    scene.publish_sized(b"r.png", &[0; 4].repeat(16), 4, 4);
    assert_eq!(scene.state.surface_authority(&layer_id("R")), SurfaceAuthority::Legacy);
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "RECTPAINT3", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(PAINT_SET)),
            scene.arg("CGACT", "X", Value::Int(1)),
            scene.arg("CGACT", "Y", Value::Int(1)),
            scene.arg("CGACT", "X2", Value::Int(2)),
            scene.arg("CGACT", "Y2", Value::Int(2)),
        ],
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "TRIM", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(15)),
        ],
    );
    assert_eq!(
        scene.state.surface_authority(&layer_id("R")),
        SurfaceAuthority::Resident
    );
    let trimmed = scene.state.surface_version(&layer_id("R")).expect("trimmed version");
    assert_eq!(trimmed.kind, SurfaceCommandKind::Filter);
    assert_eq!(
        scene.ops(),
        vec![
            (
                name_of("R"),
                SurfaceOp::Merge(Blend {
                    second: false,
                    offset: (0, 0),
                    src_alpha: 256,
                    dst_alpha: 256
                }),
            ),
            (
                name_of("R"),
                SurfaceOp::Filter {
                    region: Some((1, 1, 2, 2)),
                    op: CgactFilterOp::RectPaint3(4278190335),
                }
            ),
            (
                name_of("R"),
                SurfaceOp::Filter {
                    region: None,
                    op: CgactFilterOp::Trim(15),
                }
            ),
        ],
        "the deferred merge runs before the paint and the trim"
    );
    assert_eq!(trimmed.canvas(), SizeU32 { width: 3, height: 3 });
    assert_eq!(
        scene.state.layer_surface_size(&layer_id("R")),
        Some(SizeU32 { width: 3, height: 3 }),
        "the crop covers the merged pixel at the origin and the painted region"
    );
}

fn name_of(name: &str) -> String {
    String::from_utf8_lossy(layer_id(name).as_bytes()).into_owned()
}

#[test]
fn text_paint_is_a_surface_command_carrying_the_vertical_style() {
    let mut scene = Scene::new();
    scene.cg("T", "t.png", 10);
    scene.publish_sized(b"t.png", &[0; 4].repeat(64), 8, 8);
    scene.state.set_vertical_text(true);
    scene.state.set_text_rasterizer(|_| Some(Box::new(|_, _, _| {})));
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"T".to_vec())),
            scene.arg("CGACT", "TEXT", Value::Int(1)),
            scene.arg("CGACT", "SETSTR", Value::Str(vec![0x81, 0x75])),
            scene.arg("CGACT", "X", Value::Int(3)),
            scene.arg("CGACT", "Y", Value::Int(4)),
        ],
    );
    let base = yu_gfx::text::TextStyle::default();
    let expected = TextDraw {
        target: layer_id("T"),
        bytes: vec![0x81, 0x75],
        x: 3 + base.size_x * -5 / 100,
        y: 4 + base.size_y * 5 / 100,
        style: yu_gfx::text::TextStyle { vertical: true, ..base },
        set: 0,
        bno: None,
        image: None,
    };
    assert_eq!(scene.ops(), vec![(name_of("T"), SurfaceOp::Text(expected))]);
    assert_eq!(
        scene.state.surface_version(&layer_id("T")).map(|v| v.kind),
        Some(SurfaceCommandKind::Paint),
        "the glyph painted into the layer version at command time"
    );
    assert!(
        scene.state.text_draws.is_empty(),
        "nothing is left for a frame-time text stage"
    );
}

#[test]
fn load_installs_the_image_as_a_version_in_a_new_epoch() {
    let mut scene = Scene::new();
    scene.cg("T", "t.png", 10);
    scene.publish_sized(b"t.png", &[0; 4].repeat(64), 8, 8);
    scene.paint("T", PAINT_SET);
    scene.state.push_text_draw(
        &layer_id("T"),
        TextDraw {
            target: layer_id("T"),
            bytes: vec![b'A'],
            x: 0,
            y: 0,
            style: yu_gfx::text::TextStyle::default(),
            set: 0,
            bno: None,
            image: None,
        },
    );
    let before = scene.state.surface_version(&layer_id("T")).expect("painted version");
    assert_eq!(before.key.epoch, 0);

    assert!(
        !scene
            .state
            .install_captured(&layer_id("T"), SizeU32 { width: 3, height: 2 }, vec![0; 23]),
        "size mismatch rejected"
    );
    assert!(
        !scene.state.install_captured(
            &layer_id(":/W0/absent/child"),
            SizeU32 { width: 1, height: 1 },
            vec![0; 4]
        ),
        "orphan rejected"
    );
    let rgba: Vec<u8> = (0..6)
        .flat_map(|i| [i as u8 * 10, 255 - i as u8 * 10, i as u8 * 5, 255])
        .collect();
    assert!(
        scene
            .state
            .install_captured(&layer_id("T"), SizeU32 { width: 3, height: 2 }, rgba.clone())
    );
    let loaded = scene.state.surface_version(&layer_id("T")).expect("loaded version");
    assert_eq!(loaded.kind, SurfaceCommandKind::Load);
    assert_eq!(loaded.key.epoch, 1, "LOAD starts a new layer epoch");
    assert_eq!(loaded.canvas(), SizeU32 { width: 3, height: 2 });
    assert_eq!(loaded.pixels().rgba, rgba);
    assert_eq!(
        scene.state.layer(&layer_id("T")).map(|l| l.texture.clone()),
        Some(TextureRef::Snapshot(loaded.snapshot.expect("bound to the layer")))
    );
    assert!(scene.state.frame().text_draws.is_empty(), "LOAD clears the old text");
    assert_eq!(scene.ops().last().map(|(_, op)| op.clone()), Some(SurfaceOp::Load));
    assert_eq!(
        scene
            .state
            .layer_surface(&layer_id("T"))
            .map(|s: FrozenSurface| s.to_texture().rgba),
        Some(rgba)
    );

    assert!(scene.state.install_captured(
        &layer_id(":/W0/fresh"),
        SizeU32 { width: 1, height: 1 },
        vec![1, 2, 3, 4]
    ));
    assert_eq!(
        scene
            .state
            .surface_version(&layer_id(":/W0/fresh"))
            .map(|v| v.key.epoch),
        Some(1),
        "LOAD always establishes a new epoch, also for a layer it just created"
    );
}

fn transition(scene: &mut Scene, args: Vec<(&str, Value)>) {
    let mut values = vec![scene.arg("CGACT", "ID", Value::Str(b"T".to_vec()))];
    values.extend(args.iter().map(|(name, value)| scene.arg("CGACT", name, value.clone())));
    scene.call("CGACT", values);
}

#[test]
fn transitions_produce_the_target_version_at_command_time() {
    let mut scene = Scene::new();
    for (name, file, rgba) in [
        ("T", &b"t.png"[..], [0u8, 0, 0, 0]),
        ("U", &b"u.png"[..], [10, 20, 30, 200]),
        ("V", &b"v.png"[..], [0, 0, 255, 128]),
        ("W", &b"w.png"[..], [60, 90, 120, 255]),
    ] {
        scene.cg(name, String::from_utf8_lossy(file).as_ref(), 10);
        scene.publish_sized(file, &rgba.repeat(16), 4, 4);
    }
    scene.paint("T", PAINT_SET);
    let w = layer_id("W");
    let surface = |name: &str| scene.state.layer_surface(&layer_id(name)).unwrap().to_texture();
    let (t, u, v) = (surface("T"), surface("U"), surface("V"));

    transition(
        &mut scene,
        vec![
            ("ID2", Value::Str(b"U".to_vec())),
            ("ID3", Value::Str(b"W".to_vec())),
            ("TRANSITION", Value::Int(1)),
            ("SET", Value::Int(128)),
        ],
    );
    let blended = yu_gfx::surface::transition::blend_transition_images(&t, &u, 128, Some((4, 4)));
    assert_eq!(scene.version_pixels("W").as_deref(), Some(blended.rgba.as_slice()));
    assert_eq!(
        scene.state.surface_version(&w).map(|version| version.kind),
        Some(SurfaceCommandKind::Transition)
    );

    transition(
        &mut scene,
        vec![
            ("ID2", Value::Str(b"U".to_vec())),
            ("ID3", Value::Str(b"W".to_vec())),
            ("TRANSITION", Value::Int(1)),
            ("SET", Value::Int(200)),
            ("X", Value::Int(1)),
            ("Y", Value::Int(1)),
        ],
    );
    let anchored = yu_gfx::surface::transition::transition_into(blended, &t, &u, 1, 1, 200);
    assert_eq!(scene.version_pixels("W").as_deref(), Some(anchored.rgba.as_slice()));

    transition(
        &mut scene,
        vec![
            ("ID2", Value::Str(b"U".to_vec())),
            ("ID3", Value::Str(b"V".to_vec())),
            ("ID4", Value::Str(b"W".to_vec())),
            ("TRANSITION2", Value::Int(1)),
            ("SET", Value::Int(100)),
            ("SET2", Value::Int(50)),
        ],
    );
    let masked = yu_gfx::surface::transition::transition2_into(
        anchored,
        &t,
        &u,
        &v,
        yu_gfx::surface::transition::Transition2Params {
            dx: 0,
            dy: 0,
            set: 100,
            set2: 50,
        },
    );
    assert_eq!(scene.version_pixels("W").as_deref(), Some(masked.rgba.as_slice()));
    assert_eq!(
        scene
            .state
            .surface_commands()
            .iter()
            .map(|command| command.op.kind())
            .collect::<Vec<_>>(),
        vec![
            SurfaceCommandKind::Paint,
            SurfaceCommandKind::Transition,
            SurfaceCommandKind::Transition,
            SurfaceCommandKind::Transition
        ]
    );

    scene.state.push_text_draw(
        &layer_id("T"),
        TextDraw {
            target: layer_id("T"),
            bytes: vec![b'A'],
            x: 0,
            y: 0,
            style: yu_gfx::text::TextStyle::default(),
            set: 0,
            bno: None,
            image: None,
        },
    );
    transition(
        &mut scene,
        vec![
            ("ID2", Value::Str(b"U".to_vec())),
            ("ID3", Value::Str(b"W".to_vec())),
            ("TRANSITION", Value::Int(1)),
            ("SET", Value::Int(64)),
        ],
    );
    assert!(
        scene
            .state
            .diagnostics()
            .iter()
            .any(|diag| diag.detail.contains("could not be produced at command time")),
        "a source with pending text and no rasterizer reports at command time: {:?}",
        scene.state.diagnostics()
    );
}

#[test]
fn movie_frames_resolve_at_command_time_and_reset_with_the_frame() {
    let mut scene = Scene::new();
    scene.cg("M", "t.png", 10);
    scene.publish_sized(b"t.png", &[0; 4].repeat(16), 4, 4);
    let loader_calls = Rc::new(std::cell::Cell::new(0));
    let counter = Rc::clone(&loader_calls);
    scene.state.set_movie_loader(move |asset, frame| {
        assert_eq!(asset, b"film.ymv");
        counter.set(counter.get() + 1);
        Some(Rc::new(Texture {
            width: 4,
            height: 4,
            rgba: if frame == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }.repeat(16),
        }))
    });
    scene.state.set_movie_meta(
        b"film.ymv",
        yu_gfx::MovieInfo {
            frames: 2,
            width: 4,
            height: 4,
            fps: 1,
            has_alpha: false,
        },
    );
    let ymv = |scene: &mut Scene, frame: i64| {
        let args = vec![
            scene.arg("YMV", "ID", Value::Str(b"M".to_vec())),
            scene.arg("YMV", "FILE", Value::Str(b"film.ymv".to_vec())),
            scene.arg("YMV", "FRAME", Value::Int(frame)),
        ];
        scene.state.on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Movie,
            name: "YMV".into(),
            args,
            script: None,
            pc: None,
        });
    };
    ymv(&mut scene, 0);
    let m = layer_id("M");
    assert!(matches!(
        scene.state.layer(&m).map(|l| l.texture.clone()),
        Some(TextureRef::Movie { .. })
    ));
    assert_eq!(
        scene.state.layer_surface(&m).map(|s| s.pixel(0, 0)),
        Some(Some([255, 0, 0, 255]))
    );

    scene.copy2("M", "C");
    assert_eq!(
        scene.state.surface_version(&layer_id("C")).and_then(|v| v.pixel(3, 2)),
        Some([255, 0, 0, 255]),
        "the copy freezes the decoded frame"
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"M".to_vec())),
            scene.arg("CGACT", "RECTPAINT3", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(PAINT_SET)),
            scene.arg("CGACT", "X", Value::Int(1)),
            scene.arg("CGACT", "Y", Value::Int(1)),
            scene.arg("CGACT", "X2", Value::Int(2)),
            scene.arg("CGACT", "Y2", Value::Int(2)),
        ],
    );
    let painted = scene
        .state
        .surface_version(&m)
        .expect("movie frame materialized into a version");
    assert_eq!(painted.canvas(), SizeU32 { width: 4, height: 4 });
    assert_eq!(painted.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(
        painted.pixel(1, 1),
        Some([0, 0, 255, 255]),
        "the paint lands on the decoded frame"
    );
    let before = loader_calls.get();
    ymv(&mut scene, 1);
    assert_eq!(
        scene.state.surface_version(&m),
        None,
        "a frame change starts a new epoch"
    );
    assert_eq!(loader_calls.get(), before, "nothing decodes until a read");
    assert_eq!(
        scene.state.layer_surface(&m).map(|s| s.pixel(0, 0)),
        Some(Some([0, 0, 255, 255]))
    );
    assert_eq!(loader_calls.get(), before + 1);
}

#[test]
fn lazy_readback_errors_are_not_memoized() {
    let failing = Rc::new(Cell::new(true));
    let switch = Rc::clone(&failing);
    let surface = gpu_surface(
        SizeU32 { width: 1, height: 1 },
        SizeU32 { width: 1, height: 1 },
        Rc::new(move || {
            if switch.get() {
                return Err(yu_diag::Diag::recoverable(
                    "gpu.fake.readback",
                    yu_diag::Boundary::Platform,
                ));
            }
            Ok(Rc::new(Texture {
                width: 1,
                height: 1,
                rgba: vec![7, 8, 9, 255],
            }))
        }),
    );
    assert!(surface.read_pixels().is_err());
    assert_eq!(
        surface.to_texture().rgba,
        [0, 0, 0, 0],
        "the infallible read falls back once"
    );
    assert!(surface.read_pixels().is_err(), "nothing cached the fallback");
    failing.set(false);
    assert_eq!(
        surface.read_pixels().unwrap().rgba,
        [7, 8, 9, 255],
        "the next read retries"
    );
    assert_eq!(surface.to_texture().rgba, [7, 8, 9, 255]);
}

#[test]
fn failed_readback_keeps_the_old_version_and_reports() {
    fn settled_scene() -> Scene {
        let mut scene = Scene::new();
        scene.merged_scene();
        scene.state.on_event(&VmEvent::FrameStart { frame: 2 });
        assert_eq!(scene.version_pixels("B").as_deref(), Some(MERGED.as_slice()));
        scene
    }
    let merge = |scene: &mut Scene| {
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"B".to_vec())),
            scene.arg("CGACT", "ID2", Value::Str(b"A".to_vec())),
            scene.arg("CGACT", "MERGE", Value::Int(1)),
        ]
    };
    let mut twin = settled_scene();
    let twin_readbacks = Rc::new(Cell::new(0));
    twin.state.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&twin_readbacks),
        failing: Rc::new(Cell::new(false)),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    twin.paint("B", PAINT_SET);
    let merge_op = merge(&mut twin);
    twin.call("CGACT", merge_op);
    let expected = twin.version_pixels("A").expect("the twin merges the gpu pixels");

    let mut scene = settled_scene();
    let readbacks = Rc::new(Cell::new(0));
    let failing = Rc::new(Cell::new(false));
    scene.state.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&readbacks),
        failing: Rc::clone(&failing),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    scene.paint("B", PAINT_SET);
    scene.state.surface_version(&layer_id("B")).expect("gpu version");
    assert_eq!(
        readbacks.get(),
        0,
        "nothing reads a gpu version back until a read point"
    );
    assert_eq!(scene.state.surface_version(&layer_id("A")), None);

    failing.set(true);
    let merge_op = merge(&mut scene);
    scene.call("CGACT", merge_op.clone());
    assert_eq!(
        scene.state.surface_version(&layer_id("A")),
        None,
        "a cpu kernel that could not read its gpu source publishes nothing"
    );
    assert_eq!(readbacks.get(), 1, "the kernel reached the sink once and failed");
    assert!(
        scene
            .state
            .diagnostics()
            .iter()
            .any(|diag| diag.code.as_str() == "gpu.fake.readback"),
        "{:?}",
        scene.state.diagnostics()
    );

    failing.set(false);
    scene.call("CGACT", merge_op);
    let merged = scene
        .state
        .surface_version(&layer_id("A"))
        .expect("the retry publishes a version");
    assert_eq!(merged.kind, SurfaceCommandKind::Merge);
    assert_eq!(merged.pixels().rgba, expected, "the retry read the gpu pixels");
    assert_eq!(
        readbacks.get(),
        2,
        "the failed read and the retry each reached the sink once"
    );
}

#[test]
fn catch_up_text_over_a_failed_readback_falls_back_without_caching() {
    let mut scene = Scene::new();
    scene.cg("B", "b.png", 10);
    scene.publish(b"b.png", &BLUE);
    let readbacks = Rc::new(Cell::new(0));
    let failing = Rc::new(Cell::new(false));
    scene.state.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&readbacks),
        failing: Rc::clone(&failing),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    scene.paint("B", PAINT_SET);
    scene.state.set_text_rasterizer(|_| {
        Some(Box::new(|rgba: &mut [u8], _: u32, _: u32| {
            rgba[..4].copy_from_slice(&[255, 0, 0, 255]);
        }))
    });
    let draw = TextDraw {
        target: layer_id("B"),
        bytes: vec![b'A'],
        x: 0,
        y: 0,
        style: yu_gfx::text::TextStyle::default(),
        set: 0,
        bno: None,
        image: None,
    };
    scene.state.push_text_draw(&layer_id("B"), draw);

    failing.set(true);
    assert!(scene.state.processed_layer_pixels(&layer_id("B")).is_none());
    scene.state.on_event(&VmEvent::FrameEnd { frame: 1 });
    assert!(
        scene
            .state
            .diagnostics()
            .iter()
            .any(|diag| diag.code.as_str() == "gfx.catchup.fallback" && diag.detail.ends_with("readback")),
        "{:?}",
        scene.state.diagnostics()
    );
    failing.set(false);
    let painted = scene
        .state
        .processed_layer_pixels(&layer_id("B"))
        .expect("the retry paints the text");
    assert_eq!(
        painted.rgba,
        [255, 0, 0, 255],
        "the text lands on the read-back gpu pixels"
    );
    assert_eq!(
        readbacks.get(),
        2,
        "the failed read and the retry each reached the sink once"
    );
    scene
        .state
        .processed_layer_pixels(&layer_id("B"))
        .expect("the painted text is cached once the read succeeded");
    assert_eq!(readbacks.get(), 2, "the cache hit does not read back again");
}

#[test]
fn address_identity_never_reuses_while_weak_exists() {
    let key: Rc<[u8]> = Rc::from(&b"a.png"[..]);
    let size = SizeU32 { width: 8, height: 8 };
    let make = || FrozenAsset::from_pixels(Rc::clone(&key), Rc::new(Texture::transparent(size))).unwrap();
    let first = make();
    let handle = first.weak_storage_handle();
    let old_identity = first.storage_identity();
    assert!(handle.is_alive());
    assert!(handle.matches(&first));
    drop(first);
    assert!(!handle.is_alive(), "the strong storage is gone");
    for _ in 0..256 {
        let later = make();
        assert_ne!(
            later.storage_identity(),
            old_identity,
            "a live weak handle pins the old allocation, so no cache key can observe the address again"
        );
        assert!(!handle.matches(&later));
    }
}

#[test]
fn freeze_frame_freezes_the_presentation_frame_by_reference() {
    let mut scene = Scene::new();
    scene.cg("A", "a.png", 10);
    scene.publish(b"a.png", &HALF_RED);
    scene.assets.set_alpha_channel(Rc::from(&b"a.png"[..]), true);
    let w0 = layer_id(":/W0");
    let (frame, target) = scene.state.freeze_frame(&w0).expect("the root freezes");
    assert_eq!(target, yu_gfx::pass::PassTarget::Screen);
    let screen = frame
        .passes
        .iter()
        .find(|pass| pass.target == yu_gfx::pass::PassTarget::Screen)
        .expect("the screen pass");
    let [yu_gfx::Op::Layer(layer)] = screen.ops.as_slice() else {
        panic!("one visible layer: {:?}", screen.ops);
    };
    let TextureRef::Snapshot(id) = &layer.texture else {
        panic!("the asset reference is rewritten to a snapshot: {:?}", layer.texture);
    };
    let surface = frame.frozen_pixels.get(id).expect("the snapshot has pixels");
    assert_eq!(surface.to_texture().rgba, HALF_RED);
    assert!(layer.alpha_aware, "the asset's alpha channel survives the rewrite");
    assert!(
        matches!(
            scene.state.layer(&layer_id("A")).expect("live layer").texture,
            TextureRef::Asset(_)
        ),
        "the live layer keeps its asset"
    );

    Rc::make_mut(&mut scene.state.nodes.get_mut(&layer_id("A")).expect("layer").layer)
        .transform
        .x = 1.5;
    assert!(
        scene.state.freeze_frame(&w0).is_ok(),
        "a fractional position is no refusal for the frame path"
    );

    let g = layer_id("G");
    scene.state.create_group(&g);
    Rc::make_mut(&mut scene.state.nodes.get_mut(&g).expect("group").layer).kind = yu_gfx::LayerKind::Group {
        size: Some(SizeU32 { width: 0, height: 0 }),
    };
    scene.state.invalidate_order(&g);
    match scene.state.freeze_frame(&g) {
        Err(yu_gfx::FreezeRefusal::GroupCanvasEmpty) => {}

        other => panic!("a zero-size group refuses: {other:?}"),
    }
}
