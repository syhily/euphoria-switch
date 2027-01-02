use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use yu_gfx::Pixels;
use yu_gfx::SizeU32;
use yu_gfx::SurfaceCommand;
use yu_gfx::SurfaceCommandKind;
use yu_gfx::SurfaceSink;
use yu_gfx::SurfaceSource;
use yu_gfx::surface::Paint;
use yu_gfx::surface::Texture;
use yu_gfx::surface::command::SurfaceOp;
use yu_gfx::surface::session::GpuSurface;
use yu_gfx::surface::session::SurfaceInput;
use yu_gfx::surface::session::SurfaceOutcome;
use yu_gfx::surface::version::SurfaceVersionId;
use yu_gfx::surface::version::gpu_surface;
use yu_model::value::Value;

use crate::surface_store::MERGED;
use crate::surface_store::NoSampler;
use crate::surface_store::PAINT_SET;
use crate::surface_store::Scene;
use crate::surface_store::layer_id;
use crate::surface_store::sources;

pub(super) struct FakeGpuSink {
    pub(super) readbacks: Rc<Cell<usize>>,
    pub(super) failing: Rc<Cell<bool>>,
    pub(super) executed: RefCell<Vec<(SurfaceOp, Option<SurfaceVersionId>)>>,
    pub(super) produced: RefCell<Vec<(SurfaceVersionId, [u8; 4])>>,
    pub(super) pending: RefCell<Option<([u8; 4], SizeU32)>>,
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
                    Ok(Pixels::new(Texture {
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
    let installed = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("installed version");
    let readbacks = Rc::new(Cell::new(0));
    scene.state.surfaces.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&readbacks),
        failing: Rc::new(Cell::new(false)),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));

    scene.paint("B", PAINT_SET);
    let version = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("gpu version");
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
        scene
            .state
            .surfaces
            .surface_version(&layer_id("B"))
            .map(|v| v.sources.clone()),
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
    scene.state.surfaces.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&readbacks),
        failing: Rc::new(Cell::new(false)),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    scene.paint("B", PAINT_SET);

    scene.state.pointer_state.set_pointer(0, 0);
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
    let merged = scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("merged version");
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
        merged.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba,
        expected,
        "the cpu kernel read the gpu pixels back"
    );
    assert_eq!(readbacks.get(), 1, "both reads share the memoized readback");
}
