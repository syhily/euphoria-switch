mod budget;
mod commands;
mod gpu_sink;
mod pixels;
mod readback;
mod versions;

use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use gpu_sink::FakeGpuSink;
use smallvec::SmallVec;
use yu_gfx::CopySource;
use yu_gfx::FreezeRefusal;
use yu_gfx::FrozenSurface;
use yu_gfx::LayerId;
use yu_gfx::Pixels;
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
use yu_gfx::path::normalize;
use yu_gfx::state::CopyOffsetPair;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::surface::ResidentAssets;
use yu_gfx::surface::Texture;
use yu_gfx::surface::command::SurfaceOp;
use yu_gfx::surface::session::SurfaceInput;
use yu_gfx::surface::session::SurfaceOutcome;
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
    keepalive: Vec<Pixels>,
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
        state.assets.set_resident_assets(assets.clone());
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
        let texture = Pixels::new_as(
            Texture {
                width,
                height,
                rgba: rgba.to_vec(),
            },
            yu_gfx::HoldKind::LiveSurface,
        );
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
            .map(|texture| texture.get().rgba.clone())
    }

    fn version_pixels(&self, name: &str) -> Option<Vec<u8>> {
        self.state
            .surfaces
            .surface_version(&layer_id(name))
            .map(|version| version.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba.clone())
    }

    fn flush(&mut self) {
        self.state.on_event(&VmEvent::FrameEnd { frame: 1 });
    }

    fn ops(&self) -> Vec<(String, SurfaceOp)> {
        self.state
            .surfaces
            .surface_commands()
            .into_iter()
            .map(|c| (String::from_utf8_lossy(c.target.layer.as_bytes()).into_owned(), c.op))
            .collect()
    }

    fn commands(&self) -> Vec<(SurfaceCommandKind, String, Option<SurfaceSource>)> {
        self.state
            .surfaces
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
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("B")),
        SurfaceAuthority::Legacy
    );
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(stats.versions_created, 1);
    assert_eq!(stats.resident_layers, 1);
    assert_eq!(stats.pinned_bytes, 4);
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("B")),
        SurfaceAuthority::Resident
    );
    let version = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("installed version");
    assert_eq!(
        version.kind,
        SurfaceCommandKind::Merge,
        "the deferred merge runs at the read"
    );
    assert_eq!(version.canvas(), SizeU32 { width: 1, height: 1 });
    assert_eq!(version.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba, MERGED);
    assert!(version.snapshot.is_some(), "the merged version backs the layer texture");

    let before = scene.state.catch_up.catch_up_stats();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let after = scene.state.catch_up.catch_up_stats();
    assert_eq!(after.image_cache_hits, before.image_cache_hits + 1);
    assert_eq!(scene.state.surfaces.surface_stats().versions_created, 1);
}

#[test]
fn resident_write_publishes_a_new_version_and_retires_the_replay_log() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("installed version");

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
    let painted = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("published version");
    assert_eq!(painted.kind, SurfaceCommandKind::Paint);
    assert_ne!(painted.id, installed.id);
    assert!(painted.seq >= installed.seq);
    assert_eq!(
        painted.sources,
        sources(SurfaceSource::Version(installed.id)),
        "the paint reads the version that was current when the command ran"
    );
    assert_eq!(
        installed.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba,
        MERGED,
        "the old reader keeps its pixels"
    );
    assert!(
        painted.snapshot.is_some(),
        "the published version is bound to the layer texture"
    );

    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(stats.versions_created, 2);
    assert_eq!(stats.resident_layers, 1);
    assert_eq!(stats.installed_bytes, 0, "the publish replaced the installed version");
}

#[test]
fn copy_freezes_the_source_version_and_later_writes_leave_it_alone() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("installed version");

    scene.copy2("B", "C");
    let copied = scene
        .state
        .surfaces
        .surface_version(&layer_id("C"))
        .expect("copy version");
    assert_eq!(copied.kind, SurfaceCommandKind::Copy);
    assert_eq!(copied.sources, sources(SurfaceSource::Version(installed.id)));
    assert_eq!(copied.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba, MERGED);

    scene.paint("B", PAINT_SET);
    assert_eq!(scene.version_pixels("B").as_deref(), Some(PAINT_RGBA.as_slice()));
    assert_eq!(
        copied.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba,
        MERGED,
        "the copy is an independent version"
    );
    assert_eq!(scene.version_pixels("C").as_deref(), Some(MERGED.as_slice()));
    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(stats.pinned_bytes, 4, "the copy pins the merged pixels for the layer");
    assert_eq!(stats.installed_bytes, 0);
}

#[test]
fn hidden_layer_commands_still_publish_versions() {
    let mut scene = Scene::new();
    scene.merged_scene();
    let b = layer_id("B");
    Rc::make_mut(&mut scene.state.tree.nodes.get_mut(&b).unwrap().layer).visible = false;
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    scene.paint("B", PAINT_SET);
    assert_eq!(scene.version_pixels("B").as_deref(), Some(PAINT_RGBA.as_slice()));
}

#[test]
fn file_reset_and_load_bump_the_epoch() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("installed version");
    assert_eq!(installed.key.epoch, 0);

    scene.publish(b"c.png", &[0, 255, 0, 255]);
    scene.cg("B", "c.png", 20);
    assert_eq!(scene.state.surfaces.surface_version(&layer_id("B")), None);
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("B")),
        SurfaceAuthority::Legacy
    );

    scene.merge("A", "B");
    let republished = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("republished version");
    assert_eq!(republished.key.epoch, 1);
    assert_eq!(republished.kind, SurfaceCommandKind::Merge);
    assert_ne!(
        republished.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba,
        [0, 255, 0, 255],
        "the merge landed in the new epoch"
    );

    assert!(
        scene
            .state
            .set_layer_asset(&layer_id("B"), b"d.png".to_vec(), SizeU32 { width: 1, height: 1 })
    );
    assert_eq!(scene.state.surfaces.surface_version(&layer_id("B")), None);
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("B")),
        SurfaceAuthority::Legacy
    );
}

#[test]
fn swap_moves_the_slot_with_the_layer_identity() {
    let mut scene = Scene::new();
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    assert_eq!(scene.state.surfaces.surface_version(&layer_id("A")), None);
    scene.swap("A", "B");
    assert_eq!(scene.version_pixels("A").as_deref(), Some(MERGED.as_slice()));
    assert_eq!(scene.state.surfaces.surface_version(&layer_id("B")), None);
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("A")),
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
        .surfaces
        .surface_version(&layer_id("A"))
        .expect("A published a version");
    let painted_b = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("B published a version");
    scene.swap("A", "B");
    scene.flush();
    assert_eq!(
        scene.state.surfaces.surface_version(&layer_id("A")).map(|v| v.id),
        Some(painted_b.id),
        "A keeps B's version through FrameEnd"
    );
    assert_eq!(
        scene.state.surfaces.surface_version(&layer_id("B")).map(|v| v.id),
        Some(painted_a.id),
        "B keeps A's version through FrameEnd"
    );
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("A")),
        SurfaceAuthority::Resident
    );
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("B")),
        SurfaceAuthority::Resident
    );
    assert_eq!(scene.version_pixels("A").as_deref(), Some([0, 255, 0, 255].as_slice()));
    assert_eq!(scene.version_pixels("B").as_deref(), Some(PAINT_RGBA.as_slice()));

    scene.state.on_event(&VmEvent::FrameStart { frame: 2 });
    scene.paint("A", 0xff00_ffff);
    let edited = scene
        .state
        .surfaces
        .surface_version(&layer_id("A"))
        .expect("A publishes a new version");
    assert_eq!(
        edited.sources.as_slice(),
        [SurfaceSource::Version(painted_b.id)],
        "the edit chains from the swapped version"
    );
    assert_eq!(scene.pixels("A").as_deref(), Some([0, 255, 255, 255].as_slice()));
    assert_eq!(
        scene.state.surfaces.surface_version(&layer_id("B")).map(|v| v.id),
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
    let painted = scene
        .state
        .surfaces
        .surface_version(&layer_id("A"))
        .expect("published version");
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
        scene.state.surfaces.surface_version(&layer_id("A")).map(|v| v.id),
        Some(painted.id),
        "a screen with a child whose text cannot be painted defers the copy"
    );
    assert!(
        scene
            .state
            .diag
            .diagnostics()
            .iter()
            .any(|diag| diag.detail.contains("was not frozen: child_text_unpaintable")),
        "{:?}",
        scene.state.diag.diagnostics()
    );
    scene.flush();
    assert_eq!(
        scene.state.surfaces.surface_version(&layer_id("A")).map(|v| v.id),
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
        .surfaces
        .set_surface_sink(Box::new(Recorder { seen: Rc::clone(&seen) }));
    scene.merged_scene();
    assert_eq!(scene.pixels("B").as_deref(), Some(MERGED.as_slice()));
    let installed = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("installed version");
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
        scene.state.surfaces.surface_version(&layer_id("B")).unwrap().id
    );
    assert_eq!(scene.state.surfaces.surface_stats().flushes, 0);
    scene.flush();
    assert_eq!(scene.state.surfaces.surface_stats().flushes, 1);
    scene.state.on_event(&VmEvent::FrameStart { frame: 2 });
    assert!(
        scene.state.surfaces.surface_commands().is_empty(),
        "the journal is per tick"
    );
    assert_eq!(
        scene.state.surfaces.surface_stats().commands,
        3,
        "the counter is cumulative"
    );
}

#[test]
fn surface_stats_break_versions_down_by_kind_and_copy_source() {
    let mut scene = Scene::new();
    scene.state.surfaces.set_surface_sink(Box::new(FakeGpuSink {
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
    let stats = scene.state.surfaces.surface_stats();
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
        .surfaces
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

    Rc::make_mut(&mut scene.state.tree.nodes.get_mut(&layer_id("A")).expect("layer").layer)
        .transform
        .x = 0.5;
    scene.copy2(":/W0", "H");
    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(stats.freeze_refusals[FreezeRefusal::ChildNotExecutable.index()], 1);
    assert_eq!(
        stats.copy_sources[CopySource::Root.index()],
        2,
        "the refused copy still counts as an issued command"
    );
    assert!(
        scene
            .state
            .diag
            .diagnostics()
            .iter()
            .any(|diag| diag.detail.contains("was not frozen: child_not_executable")),
        "{:?}",
        scene.state.diag.diagnostics()
    );
    assert_eq!(
        scene.state.surfaces.pending_op_count(),
        1,
        "a moving condition keeps retrying"
    );
    scene.state.retry_pending_ops();
    assert_eq!(scene.state.surfaces.pending_op_count(), 1, "and again after the retry");

    Rc::make_mut(&mut scene.state.tree.nodes.get_mut(&layer_id("A")).expect("layer").layer)
        .transform
        .x = 0.0;
    scene.state.retry_pending_ops();
    assert_eq!(
        scene.state.surfaces.pending_op_count(),
        0,
        "the copy ran once the child became executable"
    );

    add(&mut scene.state, "PLAIN", 256, 5);
    add(&mut scene.state, "PLAIN/CHILD", 256, 6);
    scene.copy2(":/W0", "P");
    let stats = scene.state.surfaces.surface_stats();
    assert_eq!(stats.freeze_refusals[FreezeRefusal::NestedNonGroup.index()], 1);
    assert_eq!(
        scene.state.surfaces.pending_op_count(),
        0,
        "a structural refusal is not retried"
    );
    let diags = scene.state.diag.diagnostics();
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
    assert_eq!(scene.state.surfaces.surface_stats().cow_bytes, 0);
    scene.paint("C", PAINT_SET);
    assert_eq!(scene.state.surfaces.surface_stats().cow_bytes, 4);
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
