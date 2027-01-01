mod settle;

use std::rc::Rc;
use std::sync::Arc;

use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::project::Project;
use yu_gfx::GfxHost;
use yu_gfx::ParamTable;
use yu_gfx::path::normalize;
use yu_model::event::ArgValue;
use yu_model::event::CapturedImage;
use yu_model::event::CgActCall;
use yu_model::event::Domain;
use yu_model::event::GraphicsHost;
use yu_model::event::MovieInfo;
use yu_model::event::NumberedCg;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;
use yu_test_support::repo_bytes;
use yu_test_support::soft::SoftRenderer;

struct TextOnFrameStart {
    inner: GfxHost,
    pending: Option<VmEvent>,
}

impl GraphicsHost for TextOnFrameStart {
    fn apply_event(&mut self, ev: &VmEvent) {
        self.inner.apply_event(ev);
        if matches!(ev, VmEvent::FrameStart { .. })
            && let Some(pending) = self.pending.take()
        {
            self.inner.apply_event(&pending);
        }
    }

    fn apply_numbered_cg(&mut self, batch: NumberedCg<'_>) {
        self.inner.apply_numbered_cg(batch);
    }

    fn apply_cgact_prebound(&mut self, call: &CgActCall<'_>) {
        self.inner.apply_cgact_prebound(call);
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, yu_diag::Diag> {
        self.inner.query(command, args)
    }

    fn note_asset_size(&mut self, key: &[u8], width: u32, height: u32) {
        self.inner.note_asset_size(key, width, height);
    }

    fn set_vertical_text(&mut self, active: bool) {
        self.inner.set_vertical_text(active);
    }

    fn note_movie(&mut self, key: &[u8], info: MovieInfo) {
        self.inner.note_movie(key, info);
    }

    fn set_pointer(&mut self, x: i64, y: i64) {
        self.inner.set_pointer(x, y);
    }

    fn pointer(&self) -> Option<(i64, i64)> {
        self.inner.pointer()
    }

    fn capture_layer(&mut self, id: &[u8]) -> Result<Option<CapturedImage>, yu_diag::Diag> {
        self.inner.capture_layer(id)
    }

    fn restore_layer(&mut self, id: &[u8], image: &CapturedImage) -> Result<bool, yu_diag::Diag> {
        self.inner.restore_layer(id, image)
    }
}

fn call(frame: u64, name: &str, args: Vec<ArgValue>) -> VmEvent {
    VmEvent::DomainCall {
        frame,
        domain: Domain::Graphics,
        name: name.into(),
        args,
        script: None,
        pc: None,
    }
}

fn filled_text_layer(engine: &mut Engine, text: bool) -> (u64, Vec<u8>) {
    let table = ParamTable::from_tables(&engine.vm.as_ref().unwrap().tables().boot);
    let arg = |cmd: &str, name: &str, value: Value| {
        let slot = table
            .params(cmd)
            .unwrap()
            .iter()
            .position(|param| param.name == name)
            .unwrap() as u8;
        ArgValue::new(slot, value)
    };
    let src = || arg("CGACT", "ID", Value::Str(b"src".to_vec()));
    let executed_before = engine
        .wgpu_renderer()
        .and_then(|renderer| renderer.surface_sink_stats())
        .map_or(0, |stats| stats.executed);
    {
        let mut gfx = engine.state.as_ref().unwrap().borrow_mut();
        gfx.on_event(&call(
            1,
            "CG",
            vec![
                arg("CG", "ID", Value::Str(b"src".to_vec())),
                arg("CG", "FILE", Value::Str(Vec::new())),
                arg("CG", "Z", Value::Int(0)),
                arg("CG", "SX", Value::Int(64)),
                arg("CG", "SY", Value::Int(64)),
            ],
        ));
        gfx.on_event(&call(
            1,
            "CGACT",
            vec![
                src(),
                arg("CGACT", "RECTPAINT3", Value::Int(1)),
                arg("CGACT", "SET", Value::Int(0xff0c2436)),
            ],
        ));
    }
    let pending = text.then(|| {
        call(
            1,
            "CGACT",
            vec![
                src(),
                arg("CGACT", "TEXT", Value::Int(1)),
                arg("CGACT", "SETSTR", Value::Str(b"AB".to_vec())),
                arg("CGACT", "X", Value::Int(4)),
                arg("CGACT", "Y", Value::Int(4)),
            ],
        )
    });
    let state = Rc::clone(engine.state.as_ref().unwrap());
    engine
        .vm
        .as_mut()
        .unwrap()
        .set_graphics_host(Box::new(TextOnFrameStart {
            inner: GfxHost::new(state),
            pending,
        }));
    engine.tick().unwrap();
    let executed_after = engine
        .wgpu_renderer()
        .and_then(|renderer| renderer.surface_sink_stats())
        .map_or(0, |stats| stats.executed);
    let path = normalize(b"src", None, false).path;
    let pixels = engine
        .state
        .as_ref()
        .unwrap()
        .borrow()
        .layer_surface(&path)
        .unwrap()
        .to_texture()
        .rgba;
    (executed_after - executed_before, pixels)
}

struct Fixture(std::path::PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("yu-surface-text-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
        Self(root)
    }

    fn project(&self) -> Project {
        Project::discover(&self.0, None).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn options(gpu_context: Option<GpuContext>) -> (EngineOptions, String) {
    let opposans = Arc::new(repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec());
    let misans = Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec());
    let family = yu_font::FontSource::from_bytes((*misans).clone()).unwrap().catalog()[0]
        .name
        .clone();
    (
        EngineOptions {
            gpu_context,
            font_bytes: vec![opposans, misans],
            font: FontChoice::HostFont(1),
            render: true,
            ..EngineOptions::default()
        },
        family,
    )
}

fn gpu_engine(context: &GpuContext, name: &str) -> (Engine, Fixture) {
    let fixture = Fixture::new(name);
    let (opts, _) = options(Some(context.clone()));
    let engine = Engine::new(fixture.project(), opts).unwrap();
    (engine, fixture)
}

fn cpu_engine(name: &str) -> (Engine, Fixture) {
    let fixture = Fixture::new(name);
    let (opts, _) = options(None);
    let tuning = opts.tuning;
    let engine = Engine::with_renderer(fixture.project(), opts, move |store| {
        SoftRenderer::new_with_tuning(store, tuning)
    })
    .unwrap();
    (engine, fixture)
}

#[test]
fn text_command_inside_the_tick_runs_on_the_gpu_sink_and_matches_the_cpu_kernel() {
    let Ok(context) = GpuContext::new(&DeviceOptions::default()) else {
        eprintln!("skipping: GPU adapter unavailable");
        return;
    };
    let (_, family) = options(None);
    assert_ne!(family, "", "the second host font resolves to a family");

    let (mut plain, _plain_fixture) = gpu_engine(&context, "plain");
    let (plain_ops, plain_pixels) = filled_text_layer(&mut plain, false);
    let (mut painted, _painted_fixture) = gpu_engine(&context, "painted");
    let (painted_ops, gpu_pixels) = filled_text_layer(&mut painted, true);
    let (mut cpu, _cpu_fixture) = cpu_engine("cpu");
    let (cpu_ops, cpu_pixels) = filled_text_layer(&mut cpu, true);

    assert_eq!(cpu_ops, 0, "the soft renderer has no gpu sink");
    assert_eq!(
        painted_ops - plain_ops,
        1,
        "CGACT[TEXT] executes on the gpu sink inside the vm tick"
    );
    assert_ne!(gpu_pixels, plain_pixels, "the text command changes the layer");
    assert_eq!(gpu_pixels, cpu_pixels, "gpu text matches the cpu kernel byte for byte");

    plain.restart().unwrap();
    painted.restart().unwrap();
    cpu.restart().unwrap();
    let (restart_plain_ops, restart_plain_pixels) = filled_text_layer(&mut plain, false);
    let (restart_ops, restart_gpu_pixels) = filled_text_layer(&mut painted, true);
    let (_, restart_cpu_pixels) = filled_text_layer(&mut cpu, true);
    assert_eq!(
        restart_ops - restart_plain_ops,
        1,
        "CGACT[TEXT] still reaches the gpu sink after a restart"
    );
    assert_ne!(
        restart_gpu_pixels, restart_plain_pixels,
        "the text command changes the layer after a restart"
    );
    assert_eq!(
        restart_gpu_pixels, restart_cpu_pixels,
        "gpu text after a restart matches the cpu kernel"
    );
    assert_eq!(
        restart_gpu_pixels, gpu_pixels,
        "the restarted engine paints the same text"
    );
}
