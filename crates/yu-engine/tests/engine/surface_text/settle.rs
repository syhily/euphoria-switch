use std::rc::Rc;

use yu_engine::engine::Engine;
use yu_gfx::path::normalize;
use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

use crate::surface_text::call;
use crate::surface_text::cpu_engine;
use crate::surface_text::gpu_engine;

struct CommandsOnFrameStart {
    inner: yu_gfx::GfxHost,
    events: Vec<VmEvent>,
}

impl yu_model::event::GraphicsHost for CommandsOnFrameStart {
    fn apply_event(&mut self, ev: &VmEvent) {
        self.inner.apply_event(ev);
        if matches!(ev, VmEvent::FrameStart { .. }) && !self.events.is_empty() {
            let pending = self.events.remove(0);
            self.inner.apply_event(&pending);
        }
    }

    fn apply_numbered_cg(&mut self, batch: yu_model::event::NumberedCg<'_>) {
        self.inner.apply_numbered_cg(batch);
    }

    fn apply_cgact_prebound(&mut self, call: &yu_model::event::CgActCall<'_>) {
        self.inner.apply_cgact_prebound(call);
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<yu_model::value::Value, yu_diag::Diag> {
        self.inner.query(command, args)
    }

    fn note_asset_size(&mut self, key: &[u8], width: u32, height: u32) {
        self.inner.note_asset_size(key, width, height);
    }

    fn set_vertical_text(&mut self, active: bool) {
        self.inner.set_vertical_text(active);
    }

    fn note_movie(&mut self, key: &[u8], info: yu_model::event::MovieInfo) {
        self.inner.note_movie(key, info);
    }

    fn set_pointer(&mut self, x: i64, y: i64) {
        self.inner.set_pointer(x, y);
    }

    fn pointer(&self) -> Option<(i64, i64)> {
        self.inner.pointer()
    }

    fn capture_layer(&mut self, id: &[u8]) -> Result<Option<yu_model::event::CapturedImage>, yu_diag::Diag> {
        self.inner.capture_layer(id)
    }

    fn restore_layer(&mut self, id: &[u8], image: &yu_model::event::CapturedImage) -> Result<bool, yu_diag::Diag> {
        self.inner.restore_layer(id, image)
    }
}

fn arg(table: &yu_gfx::ParamTable, cmd: &str, name: &str, value: yu_model::value::Value) -> ArgValue {
    let slot = table
        .params(cmd)
        .unwrap()
        .iter()
        .position(|param| param.name == name)
        .unwrap() as u8;
    ArgValue::new(slot, value)
}

fn script(table: &yu_gfx::ParamTable) -> Vec<VmEvent> {
    let paint = |set: i64| {
        call(
            1,
            "CGACT",
            vec![
                arg(table, "CGACT", "ID", yu_model::value::Value::Str(b"src".to_vec())),
                arg(table, "CGACT", "RECTPAINT3", yu_model::value::Value::Int(1)),
                arg(table, "CGACT", "SET", yu_model::value::Value::Int(set)),
                arg(table, "CGACT", "X", yu_model::value::Value::Int(8)),
                arg(table, "CGACT", "Y", yu_model::value::Value::Int(8)),
                arg(table, "CGACT", "X2", yu_model::value::Value::Int(20)),
                arg(table, "CGACT", "Y2", yu_model::value::Value::Int(20)),
            ],
        )
    };
    vec![
        call(
            1,
            "CG",
            vec![
                arg(table, "CG", "ID", yu_model::value::Value::Str(b"src".to_vec())),
                arg(table, "CG", "FILE", yu_model::value::Value::Str(Vec::new())),
                arg(table, "CG", "Z", yu_model::value::Value::Int(0)),
                arg(table, "CG", "SX", yu_model::value::Value::Int(64)),
                arg(table, "CG", "SY", yu_model::value::Value::Int(64)),
            ],
        ),
        paint(0xff0c2436),
        call(
            1,
            "CGACT",
            vec![
                arg(table, "CGACT", "ID", yu_model::value::Value::Str(b"src".to_vec())),
                arg(table, "CGACT", "TEXT", yu_model::value::Value::Int(1)),
                arg(table, "CGACT", "SETSTR", yu_model::value::Value::Str(b"AB".to_vec())),
                arg(table, "CGACT", "X", yu_model::value::Value::Int(4)),
                arg(table, "CGACT", "Y", yu_model::value::Value::Int(4)),
            ],
        ),
        paint(0xff102030),
        paint(0xff304050),
        paint(0xff506070),
        paint(0xff708090),
    ]
}

fn install(engine: &mut Engine, events: Vec<VmEvent>) {
    let state = Rc::clone(engine.state.as_ref().unwrap());
    engine
        .vm
        .as_mut()
        .unwrap()
        .set_graphics_host(Box::new(CommandsOnFrameStart {
            inner: yu_gfx::GfxHost::new(state),
            events,
        }));
}

#[test]
fn skipped_renders_settle_the_sink_encoder_before_the_next_tick() {
    let Ok(context) = GpuContext::new(&DeviceOptions::default()) else {
        eprintln!("skipping: GPU adapter unavailable");
        return;
    };
    let (mut gpu, _gpu_fixture) = gpu_engine(&context, "settle-gpu");
    let (mut cpu, _cpu_fixture) = cpu_engine("settle-cpu");
    for engine in [&mut gpu, &mut cpu] {
        let table = yu_gfx::ParamTable::from_tables(&engine.vm.as_ref().unwrap().tables().boot);
        install(engine, script(&table));
    }
    let now = std::time::Instant::now();
    for tick in 0..7 {
        let at = now + std::time::Duration::from_millis(16 * tick);
        gpu.tick_realtime_skip_render_at(at).unwrap();
        cpu.tick_realtime_skip_render_at(at).unwrap();
    }
    let stats = gpu.wgpu_renderer().unwrap().surface_sink_stats().unwrap();
    assert_eq!(
        (stats.executed, stats.submits),
        (6, 6),
        "each skipped tick settled the sink encoder, fill-source paints included"
    );
    gpu.tick().unwrap();
    cpu.tick().unwrap();
    let path = normalize(b"src", None, false).path;
    let gpu_pixels = gpu
        .state
        .as_ref()
        .unwrap()
        .borrow()
        .layer_surface(&path)
        .unwrap()
        .to_texture()
        .rgba;
    let cpu_pixels = cpu
        .state
        .as_ref()
        .unwrap()
        .borrow()
        .layer_surface(&path)
        .unwrap()
        .to_texture()
        .rgba;
    assert_eq!(
        gpu_pixels, cpu_pixels,
        "the settled text survives the later vertex writes"
    );
    let renderer = gpu.wgpu_renderer().unwrap();
    assert_eq!(renderer.gpu_memory().unaccounted_groups, 0);
    assert!(renderer.audit_bind_groups().is_empty());
}
