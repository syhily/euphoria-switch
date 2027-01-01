use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use yu_format::script::yscm::Arg;
use yu_format::script::yscm::Command;
use yu_format::script::yscm::CommandTable;
use yu_gfx::CopySource;
use yu_gfx::FreezeRefusal;
use yu_gfx::SurfaceCommandKind;
use yu_gfx::SurfaceOpClass;
use yu_gfx::TextureRef;
use yu_gfx::TextureSampler;
use yu_gfx::Viewport;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::path;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_render::core::RenderTuning;
use yu_render::core::TextComposer;
use yu_render::core::TextureStore;
use yu_render::driver::FrameRenderer;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::WgpuRenderer;

type SharedState = Rc<RefCell<GfxState>>;

struct VersionSampler;

impl TextureSampler for VersionSampler {
    fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
        None
    }

    fn sample(&mut self, _: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
        None
    }
}
type Checkpoint<'a> = &'a mut dyn FnMut(&str);
type Step = fn(&GpuContext, Checkpoint<'_>) -> Result<(), String>;

const COLOURS: [i64; 4] = [0x8040_2010, 0xff33_66cc, 0x1020_3040, 0xcc66_33ff];

fn table() -> ParamTable {
    let commands = [
        ("CG", &["ID", "FILE", "Z", "E", "SX", "SY"][..]),
        ("CGEND", &["ID"][..]),
        (
            "CGACT",
            &[
                "ID",
                "ID2",
                "ID3",
                "MERGE",
                "COPY2",
                "SIZE",
                "SX",
                "SY",
                "RESIZE",
                "TRIM",
                "TRANSITION",
                "SET",
                "SET2",
                "X",
                "Y",
                "X2",
                "Y2",
                "RECTPAINT3",
                "REVERSE",
                "TEXT",
                "SETSTR",
            ][..],
        ),
        ("CGINFO", &["ID", "ONMOUSE", "SET", "SET2"][..]),
    ];
    let commands = commands
        .iter()
        .map(|(name, params)| Command {
            name: (*name).into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|param| Arg {
                    name: (*param).into(),
                    flag: u8::from(matches!(*param, "ID" | "ID2" | "ID3" | "FILE")),
                    kind: 0,
                })
                .collect(),
        })
        .collect();
    let table = CommandTable {
        version: 474,
        commands,
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    ParamTable::new(YscmTable::from_format(table).expect("built-in command table"))
}

fn switch_tuning() -> RenderTuning {
    RenderTuning {
        exact_compute: true,
        exact_carry_relaxed: true,
        raster_simple_layers: true,
        pipeline_prewarm: false,
        ..Default::default()
    }
}

fn layer(name: &str) -> LayerId {
    path::normalize(name.as_bytes(), None, false).path
}

fn text(name: &str) -> Value {
    Value::Str(name.as_bytes().to_vec())
}

fn percentile(sorted: &[u64], q: usize) -> u64 {
    sorted
        .get((sorted.len().saturating_sub(1)) * q / 100)
        .copied()
        .unwrap_or(0)
}

fn percentiles(values: &[u64]) -> (u64, u64, u64) {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    (
        percentile(&sorted, 50),
        percentile(&sorted, 95),
        percentile(&sorted, 99),
    )
}

fn percentiles_sorted(values: &[u64]) -> (u64, u64, u64) {
    (
        percentile(values, 50),
        percentile(values, 95),
        *values.last().unwrap_or(&0),
    )
}

#[derive(Clone, Copy, Default)]
struct Sample {
    tick_us: u64,
    apply_us: u64,
    versions: u64,
    cow_bytes: u64,
    flushes: u64,
    executed: u64,
    submits: u64,
    readpoint_submits: u64,
    upload_bytes: u64,
    readback_bytes: u64,
    readback_us: u64,
    retired: u64,
    resident_bytes: usize,
    input_bytes: usize,
    gpu_total: usize,
    draw_calls: u64,
    skipped: usize,
    kind_calls: [u64; SurfaceCommandKind::COUNT],
    kind_gpu: [u64; SurfaceCommandKind::COUNT],
    kind_us: [u64; SurfaceCommandKind::COUNT],
    copy_sources: [u64; CopySource::COUNT],
    kind_kernel_ns: [u64; SurfaceCommandKind::COUNT],
    op_calls: [u64; SurfaceOpClass::COUNT],
    op_gpu: [u64; SurfaceOpClass::COUNT],
    freeze_refusals: [u64; FreezeRefusal::COUNT],
}

struct Scene {
    state: SharedState,
    renderer: WgpuRenderer,
    table: ParamTable,
    keepalive: Vec<Rc<yu_gfx::surface::Texture>>,
}

impl Scene {
    fn new(
        ctx: &GpuContext,
        width: u32,
        height: u32,
        sink: bool,
        text: Option<Rc<RefCell<TextComposer>>>,
    ) -> Result<Self, String> {
        let table = table();
        let state = Rc::new(RefCell::new(GfxState::new(
            table.clone(),
            GfxConfig::new(Viewport::new(width, height)),
        )));
        let textures = TextureStore::new(Box::new(yu_vfs::MemSource::new()), Vec::new());
        let mut renderer = WgpuRenderer::new_with_context_and_tuning(textures, ctx.clone(), switch_tuning())
            .map_err(|diag| diag.to_string())?;
        if let Some(text) = &text {
            if !FrameRenderer::adopt_text_composer(&mut renderer, Rc::clone(text)) {
                return Err("the wgpu renderer refused the shared text composer".into());
            }
            yu_engine::engine::connect_command_text(&mut state.borrow_mut(), Rc::clone(text));
        }
        if sink && !FrameRenderer::install_surface_sink(&mut renderer, &state) {
            return Err("the surface sink refused to install".into());
        }
        Ok(Self {
            state,
            renderer,
            table,
            keepalive: Vec::new(),
        })
    }

    fn cpu(ctx: &GpuContext, width: u32, height: u32) -> Result<Self, String> {
        Self::new(ctx, width, height, false, None)
    }

    fn gpu(ctx: &GpuContext, width: u32, height: u32) -> Result<Self, String> {
        Self::new(ctx, width, height, true, None)
    }

    fn cpu_with_text(
        ctx: &GpuContext,
        width: u32,
        height: u32,
        text: Rc<RefCell<TextComposer>>,
    ) -> Result<Self, String> {
        Self::new(ctx, width, height, false, Some(text))
    }

    fn gpu_with_text(
        ctx: &GpuContext,
        width: u32,
        height: u32,
        text: Rc<RefCell<TextComposer>>,
    ) -> Result<Self, String> {
        Self::new(ctx, width, height, true, Some(text))
    }

    fn event(&mut self, event: &VmEvent) {
        self.state.borrow_mut().on_event(event);
    }

    fn args(&self, command: &str, params: &[(&str, Value)]) -> Vec<ArgValue> {
        params
            .iter()
            .map(|(name, value)| {
                let slot = self
                    .table
                    .params(command)
                    .unwrap_or(&[])
                    .iter()
                    .position(|param| param.name == *name)
                    .unwrap_or(0);
                ArgValue::new(slot as u8, value.clone())
            })
            .collect()
    }

    fn call(&mut self, frame: u64, command: &str, params: &[(&str, Value)]) {
        let event = VmEvent::DomainCall {
            frame,
            domain: Domain::Graphics,
            name: command.into(),
            args: self.args(command, params),
            script: None,
            pc: None,
        };
        self.event(&event);
    }

    fn paint(&mut self, frame: u64, id: &str, set: i64, size: SizeU32) {
        let inset = |value: u32| i64::from(value / 4);
        self.call(
            frame,
            "CGACT",
            &[
                ("ID", text(id)),
                ("RECTPAINT3", Value::Int(1)),
                ("SET", Value::Int(set)),
                ("X", Value::Int(inset(size.width))),
                ("Y", Value::Int(inset(size.height))),
                ("X2", Value::Int(i64::from(size.width) - 1 - inset(size.width))),
                ("Y2", Value::Int(i64::from(size.height) - 1 - inset(size.height))),
            ],
        );
    }

    fn cg(&mut self, frame: u64, id: &str, file: &str, z: i64, size: Option<SizeU32>) {
        let mut params = vec![
            ("ID", text(id)),
            ("FILE", text(file)),
            ("Z", Value::Int(z)),
            ("E", Value::Int(1)),
        ];
        if let Some(size) = size {
            params.push(("SX", Value::Int(i64::from(size.width))));
            params.push(("SY", Value::Int(i64::from(size.height))));
        }
        self.call(frame, "CG", &params);
    }

    fn publish(&mut self, key: &[u8], width: u32, height: u32) {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                rgba.extend_from_slice(&[(x * 7) as u8, (y * 5) as u8, ((x + y) * 3) as u8, 255]);
            }
        }
        let pixels = Rc::new(yu_gfx::surface::Texture { width, height, rgba });
        let mut state = self.state.borrow_mut();
        state.resident_assets().publish(Rc::from(key), &pixels);
        state.set_asset_size(key, SizeU32 { width, height });
        drop(state);
        self.renderer
            .textures_mut()
            .insert_rgba(key, width, height, pixels.rgba.clone());
        self.keepalive.push(pixels);
    }

    fn pixels(&mut self, id: &str) -> Option<(SizeU32, Vec<u8>)> {
        let surface = self.state.borrow_mut().layer_surface(&layer(id))?;
        let texture = surface.to_texture();
        Some((
            SizeU32 {
                width: texture.width,
                height: texture.height,
            },
            texture.rgba,
        ))
    }

    fn on_mouse(&mut self, id: &str) -> Result<Value, String> {
        let args = self.args("CGINFO", &[("ID", text(id)), ("ONMOUSE", Value::Int(1))]);
        self.state
            .borrow_mut()
            .query_info_with("CGINFO", &args, Some(&mut VersionSampler))
            .map_err(|diag| diag.to_string())
    }

    fn sample(&mut self) -> Sample {
        let phases = self.renderer.render_phases();
        let sink = self.renderer.surface_sink_stats().unwrap_or_default();
        let store = self.state.borrow().surface_stats();
        Sample {
            apply_us: phases.surface.command_apply_us,
            versions: store.versions_created,
            cow_bytes: store.cow_bytes,
            flushes: store.flushes,
            executed: sink.executed,
            submits: sink.submits,
            readpoint_submits: sink.readpoint_submits,
            upload_bytes: phases.transfer.upload_bytes + sink.upload_bytes,
            readback_bytes: sink.readback_bytes,
            readback_us: sink.readback_us,
            retired: phases.surface.retired_after_fence,
            resident_bytes: sink.resident_bytes,
            input_bytes: sink.input_bytes,
            gpu_total: self.renderer.gpu_memory().total,
            draw_calls: phases.draw_calls,
            skipped: 0,
            tick_us: 0,
            kind_calls: store.kind_calls,
            kind_gpu: store.kind_gpu,
            kind_us: store.kind_us,
            copy_sources: store.copy_sources,
            kind_kernel_ns: store.kind_kernel_ns,
            op_calls: store.op_calls,
            op_gpu: store.op_gpu,
            freeze_refusals: store.freeze_refusals,
        }
    }

    fn tick(&mut self, frame: u64, body: impl FnOnce(&mut Self)) -> Result<Sample, String> {
        let started = Instant::now();
        self.event(&VmEvent::FrameStart { frame });
        body(self);
        self.event(&VmEvent::FrameEnd { frame });
        let built = self.state.borrow().frame();
        let out = self
            .renderer
            .render_frame_streaming(&built)
            .map_err(|diag| diag.to_string())?;
        let mut sample = self.sample();
        sample.draw_calls = out.stats.draw_calls;
        sample.skipped = out.report.skipped_ops_total as usize;
        sample.tick_us = started.elapsed().as_micros() as u64;
        Ok(sample)
    }

    fn sink_stats(&self) -> yu_render::wgpu::SurfaceSinkStats {
        self.renderer.surface_sink_stats().unwrap_or_default()
    }

    fn check_sink(&self, step: &str) -> Result<(), String> {
        let sink = self.sink_stats();
        if sink.readback_failures != 0 {
            return Err(format!("{step}: {} sink readbacks failed", sink.readback_failures));
        }
        Ok(())
    }
}

fn kinds_summary(first: &Sample, last: &Sample) -> String {
    let mut out = String::new();
    for kind in SurfaceCommandKind::ALL {
        let index = kind.index();
        let calls = last.kind_calls[index].saturating_sub(first.kind_calls[index]);
        if calls == 0 {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&format!(
            "{}={}/{}gpu/{}us/{}kus",
            kind.name(),
            calls,
            last.kind_gpu[index].saturating_sub(first.kind_gpu[index]),
            last.kind_us[index].saturating_sub(first.kind_us[index]),
            (last.kind_kernel_ns[index].saturating_sub(first.kind_kernel_ns[index])) / 1000
        ));
    }
    out
}

fn ops_summary(first: &Sample, last: &Sample) -> String {
    SurfaceOpClass::ALL
        .iter()
        .filter_map(|class| {
            let delta = last.op_calls[class.index()].saturating_sub(first.op_calls[class.index()]);
            (delta > 0).then(|| {
                format!(
                    "{}={}/{}",
                    class.name(),
                    delta,
                    last.op_gpu[class.index()].saturating_sub(first.op_gpu[class.index()])
                )
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn refusals_summary(first: &Sample, last: &Sample) -> String {
    let out: Vec<String> = FreezeRefusal::ALL
        .iter()
        .filter_map(|refusal| {
            let delta = last.freeze_refusals[refusal.index()].saturating_sub(first.freeze_refusals[refusal.index()]);
            (delta > 0).then(|| format!("{}={}", refusal.name(), delta))
        })
        .collect();
    if out.is_empty() {
        "none".to_owned()
    } else {
        out.join(" ")
    }
}

fn copy_sources_summary(first: &Sample, last: &Sample) -> String {
    CopySource::ALL
        .iter()
        .map(|source| {
            let index = source.index();
            format!(
                "{}={}",
                source.name(),
                last.copy_sources[index].saturating_sub(first.copy_sources[index])
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn summary(samples: &[Sample]) -> String {
    let (first, last) = (samples[0], samples[samples.len() - 1]);
    let tick_us: Vec<u64> = samples.iter().map(|sample| sample.tick_us).collect();
    let apply_us: Vec<u64> = samples.iter().map(|sample| sample.apply_us).collect();
    let (tick_p50, tick_p95, tick_p99) = percentiles(&tick_us);
    let (apply_p50, apply_p95, _) = percentiles(&apply_us);
    format!(
        "ticks={} tick_us p50/p95/p99={tick_p50}/{tick_p95}/{tick_p99} command_apply_us p50/p95={apply_p50}/{apply_p95} versions={} cow_bytes={} flushes={} encoder_submits={} readpoint_submits={} sink_executed={} upload_bytes={} readback_bytes={} readback_us={} retired_after_fence={} resident_bytes={} input_bytes={} gpu_total={} draw_calls={} skipped={} kinds: {} ops: {} copy_sources: {} refusals: {}",
        samples.len(),
        last.versions.saturating_sub(first.versions),
        last.cow_bytes.saturating_sub(first.cow_bytes),
        last.flushes.saturating_sub(first.flushes),
        last.submits.saturating_sub(first.submits),
        last.readpoint_submits.saturating_sub(first.readpoint_submits),
        last.executed.saturating_sub(first.executed),
        last.upload_bytes.saturating_sub(first.upload_bytes),
        last.readback_bytes.saturating_sub(first.readback_bytes),
        last.readback_us.saturating_sub(first.readback_us),
        last.retired.saturating_sub(first.retired),
        last.resident_bytes,
        last.input_bytes,
        last.gpu_total,
        last.draw_calls.saturating_sub(first.draw_calls),
        samples.iter().map(|sample| sample.skipped).sum::<usize>(),
        kinds_summary(&first, &last),
        ops_summary(&first, &last),
        copy_sources_summary(&first, &last),
        refusals_summary(&first, &last),
    )
}

fn same_pixels(
    cpu: &mut Scene,
    gpu: &mut Scene,
    name: &str,
    label: &str,
    checkpoint: Checkpoint<'_>,
) -> Result<(), String> {
    let (cpu_size, cpu_pixels) = cpu
        .pixels(name)
        .ok_or_else(|| format!("CPU twin has no {name} pixels"))?;
    let (gpu_size, gpu_pixels) = gpu
        .pixels(name)
        .ok_or_else(|| format!("GPU sink has no {name} pixels"))?;
    if cpu_size != gpu_size || cpu_pixels.len() != gpu_pixels.len() {
        return Err(format!("{label}: size {cpu_size:?} vs {gpu_size:?}"));
    }
    let worst = cpu_pixels
        .iter()
        .zip(&gpu_pixels)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    checkpoint(&format!(
        "{label} ({}x{}): max channel delta {worst}",
        cpu_size.width, cpu_size.height
    ));
    if worst != 0 {
        return Err(format!("{label}: GPU pixels differ from the CPU kernel by {worst}"));
    }
    Ok(())
}

fn parity(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    let mut cpu = Scene::cpu(ctx, 64, 64)?;
    let mut gpu = Scene::gpu(ctx, 64, 64)?;
    for scene in [&mut cpu, &mut gpu] {
        scene.publish(b"a", 64, 64);
        scene.publish(b"b", 64, 64);
        scene.publish(b"out", 64, 64);
        scene.event(&VmEvent::FrameStart { frame: 1 });
        scene.cg(1, "A", "a", 0, None);
        scene.cg(1, "B", "b", 1, None);
        scene.cg(1, "OUT", "out", 2, None);
        scene.cg(1, "C", "", 3, Some(SizeU32 { width: 64, height: 64 }));
        scene.cg(1, "D", "", 4, Some(SizeU32 { width: 32, height: 32 }));
        scene.cg(1, "E", "", 5, Some(SizeU32 { width: 32, height: 32 }));
        scene.cg(1, "F", "", 6, Some(SizeU32 { width: 32, height: 32 }));
        scene.cg(1, "H", "", 8, Some(SizeU32 { width: 64, height: 64 }));
        scene.cg(1, "S", "", 9, None);
        scene.paint(1, "C", COLOURS[1], SizeU32 { width: 64, height: 64 });
        scene.call(
            1,
            "CGACT",
            &[("ID", text("C")), ("TRIM", Value::Int(1)), ("SET", Value::Int(15))],
        );
        scene.call(
            1,
            "CGACT",
            &[("ID", text("A")), ("ID2", text("B")), ("MERGE", Value::Int(1))],
        );
        scene.call(1, "CGACT", &[("ID", text("B")), ("REVERSE", Value::Int(1))]);
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("A")),
                ("ID2", text("D")),
                ("SIZE", Value::Int(1)),
                ("SX", Value::Int(32)),
                ("SY", Value::Int(32)),
            ],
        );
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("A")),
                ("ID2", text("E")),
                ("RESIZE", Value::Int(1)),
                ("X", Value::Int(8)),
                ("Y", Value::Int(8)),
                ("X2", Value::Int(39)),
                ("Y2", Value::Int(39)),
            ],
        );
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("A")),
                ("ID2", text("F")),
                ("COPY2", Value::Int(1)),
                ("X", Value::Int(4)),
                ("Y", Value::Int(4)),
                ("X2", Value::Int(35)),
                ("Y2", Value::Int(35)),
            ],
        );
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("A")),
                ("ID2", text("B")),
                ("ID3", text("H")),
                ("TRANSITION", Value::Int(1)),
                ("SET", Value::Int(100)),
            ],
        );
        scene.call(
            1,
            "CGACT",
            &[("ID", text(":/W0/")), ("ID2", text("S")), ("COPY2", Value::Int(1))],
        );
        scene.event(&VmEvent::FrameEnd { frame: 1 });
    }
    let sink = gpu.sink_stats();
    checkpoint(&format!(
        "sink executed={} flushes={} readbacks={} upload_bytes={} readback_us={}",
        sink.executed, sink.flushes, sink.readbacks, sink.upload_bytes, sink.readback_us
    ));
    gpu.check_sink("parity")?;
    if sink.executed == 0 {
        return Err("the sink executed nothing on this device".into());
    }
    for (name, label) in [
        ("C", "RECTPAINT3+TRIM"),
        ("B", "MERGE+REVERSE"),
        ("D", "SIZE"),
        ("E", "RESIZE"),
        ("F", "COPY2 region"),
        ("H", "TRANSITION"),
        ("S", "COPY2 :/W0/"),
    ] {
        same_pixels(&mut cpu, &mut gpu, name, label, checkpoint)?;
    }
    cpu.state.borrow_mut().set_pointer(10, 10);
    gpu.state.borrow_mut().set_pointer(10, 10);
    let cpu_colour = cpu.on_mouse("D")?;
    let gpu_colour = gpu.on_mouse("D")?;
    checkpoint(&format!("CGINFO ONMOUSE cpu={cpu_colour:?} gpu={gpu_colour:?}"));
    if cpu_colour != gpu_colour {
        return Err("CGINFO ONMOUSE read a different pixel through the sink".into());
    }
    Ok(())
}

fn text_parity(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    let font = crate::host_fonts().into_iter().next().ok_or("the host ships no font")?;
    let family = yu_font::FontSource::from_bytes((*font).clone())
        .map_err(|diag| diag.to_string())?
        .catalog()[0]
        .name
        .clone();
    let composer = Rc::new(RefCell::new(TextComposer::with_tuning(switch_tuning())));
    {
        let mut composer = composer.borrow_mut();
        composer.add_font_bytes(&[font]);
        composer.set_default_font(Some(family));
    }
    let mut cpu = Scene::cpu_with_text(ctx, 64, 64, Rc::clone(&composer))?;
    let mut gpu = Scene::gpu_with_text(ctx, 64, 64, Rc::clone(&composer))?;
    for scene in [&mut cpu, &mut gpu] {
        scene.event(&VmEvent::FrameStart { frame: 1 });
        scene.cg(1, "T", "", 0, Some(SizeU32 { width: 64, height: 64 }));
        scene.paint(1, "T", COLOURS[2], SizeU32 { width: 64, height: 64 });
    }
    let before = gpu.sink_stats().executed;
    for scene in [&mut cpu, &mut gpu] {
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("T")),
                ("TEXT", Value::Int(1)),
                ("SETSTR", Value::Str(b"AB".to_vec())),
                ("X", Value::Int(8)),
                ("Y", Value::Int(8)),
            ],
        );
    }
    let executed = gpu.sink_stats().executed.saturating_sub(before);
    gpu.check_sink("text parity")?;
    checkpoint(&format!("CGACT[TEXT]: sink executed {executed} for the command"));
    if executed != 1 {
        return Err("CGACT[TEXT] did not run on the gpu sink".into());
    }
    same_pixels(&mut cpu, &mut gpu, "T", "CGACT[TEXT]", checkpoint)
}

fn readback_latency(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    for (width, height) in [(1u32, 1u32), (64, 64), (1280, 720), (1920, 1080)] {
        let mut scene = Scene::gpu(ctx, width.max(64), height.max(64))?;
        scene.event(&VmEvent::FrameStart { frame: 1 });
        scene.cg(1, "P", "", 0, Some(SizeU32 { width, height }));
        let mut samples = Vec::new();
        let mut bytes = 0usize;
        let mut size = SizeU32 { width, height };
        for run in 0..7u64 {
            scene.paint(
                1,
                "P",
                COLOURS[(run % 4) as usize] + run as i64,
                SizeU32 { width, height },
            );
            let started = Instant::now();
            let (size_, pixels) = scene.pixels("P").ok_or("readback lost the painted layer")?;
            samples.push(started.elapsed().as_micros() as u64);
            bytes = pixels.len();
            size = size_;
        }
        let (p50, _, max) = percentiles_sorted(&samples);
        scene.check_sink("readback latency")?;
        checkpoint(&format!(
            "save read point {}x{} ({bytes} bytes): p50={p50}us max={max}us",
            size.width, size.height
        ));
    }
    Ok(())
}

fn read_points_per_tick(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    const LAYERS: u64 = 8;
    for reads in [0u64, 1, 2, 4, 8] {
        let mut scene = Scene::gpu(ctx, 1280, 720)?;
        scene.publish(b"tile", 320, 180);
        let mut samples = Vec::new();
        for tick in 0..40u64 {
            let frame = tick + 2;
            let sample = scene.tick(frame, |scene| {
                for index in 0..LAYERS {
                    let name = format!("L{index}");
                    if tick == 0 {
                        scene.cg(frame, &name, "tile", index as i64, None);
                    }
                    scene.paint(
                        frame,
                        &name,
                        COLOURS[(tick % 4) as usize] + index as i64,
                        SizeU32 {
                            width: 320,
                            height: 180,
                        },
                    );
                }
                for index in 0..reads {
                    if scene.pixels(&format!("L{index}")).is_none() {
                        return;
                    }
                }
            })?;
            samples.push(sample);
        }
        scene.check_sink("read points per tick")?;
        let first = samples[0];
        let last = samples[samples.len() - 1];
        let readback_bytes = last.readback_bytes.saturating_sub(first.readback_bytes);
        if reads > 0 && readback_bytes == 0 {
            return Err(format!("read points={reads}: the reads never reached the GPU readback"));
        }
        let readpoint_submits = last.readpoint_submits.saturating_sub(first.readpoint_submits);
        if reads > 0 && readpoint_submits < samples.len() as u64 - 1 {
            return Err(format!(
                "read points={reads}: {readpoint_submits} read-point submits for {} reading ticks",
                samples.len() - 1
            ));
        }
        checkpoint(&format!("read points={reads}: {}", summary(&samples)));
    }
    Ok(())
}

fn scene_matrix(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    for (width, height) in [(1280u32, 720u32), (1920, 1080)] {
        let full = SizeU32 { width, height };
        for scene_name in ["dialogue", "menu", "transition", "cg-switch"] {
            let mut scene = Scene::gpu(ctx, width, height)?;
            let art: Vec<u8> = (0..width * height * 4).map(|index| (index % 251) as u8).collect();
            scene.publish(b"full", width, height);
            scene.publish(b"band", 640, 120);
            scene.publish(b"tile", 160, 90);
            scene.publish(b"thumb", 256, 144);
            let mut samples = Vec::new();
            let ticks = if scene_name == "transition" { 60 } else { 300 };
            for tick in 0..ticks {
                let frame = tick + 2;
                let sample = scene.tick(frame, |scene| match scene_name {
                    "dialogue" => {
                        if tick == 0 {
                            scene.cg(frame, "PAGE", "full", 0, None);
                            scene.cg(frame, "TEXT", "band", 1, None);
                        }
                        scene.paint(
                            frame,
                            "TEXT",
                            COLOURS[(tick % 4) as usize] + tick as i64 % 100,
                            SizeU32 {
                                width: 640,
                                height: 120,
                            },
                        );
                        if tick % 7 == 0 {
                            scene.call(
                                frame,
                                "CGACT",
                                &[
                                    ("ID", text("TEXT")),
                                    ("ID2", text("PAGE")),
                                    ("COPY2", Value::Int(1)),
                                    ("X", Value::Int(32)),
                                    ("Y", Value::Int(480)),
                                    ("X2", Value::Int(600)),
                                    ("Y2", Value::Int(560)),
                                ],
                            );
                        }
                    }
                    "menu" => {
                        if tick == 0 {
                            for index in 0..20u64 {
                                scene.cg(frame, &format!("M{index}"), "tile", index as i64, None);
                            }
                        }
                        for index in [tick % 20, (tick + 7) % 20] {
                            scene.paint(
                                frame,
                                &format!("M{index}"),
                                COLOURS[(tick % 4) as usize] + index as i64,
                                SizeU32 { width: 160, height: 90 },
                            );
                        }
                    }
                    "transition" => {
                        if tick == 0 {
                            scene.cg(frame, "FROM", "full", 0, None);
                            scene.cg(frame, "TO", "full", 1, None);
                            scene.cg(frame, "OUT", "full", 2, None);
                        }
                        scene.call(
                            frame,
                            "CGACT",
                            &[
                                ("ID", text("FROM")),
                                ("ID2", text("TO")),
                                ("ID3", text("OUT")),
                                ("TRANSITION", Value::Int(1)),
                                ("SET", Value::Int((tick % 256) as i64)),
                            ],
                        );
                    }
                    _ => {
                        if tick % 30 == 0 {
                            let id = layer("CG");
                            scene.state.borrow_mut().install_captured(&id, full, art.clone());
                            scene.cg(frame, "THUMB", "thumb", 1, None);
                        }
                        scene.call(
                            frame,
                            "CGACT",
                            &[
                                ("ID", text("CG")),
                                ("ID2", text("THUMB")),
                                ("COPY2", Value::Int(1)),
                                ("X", Value::Int(64)),
                                ("Y", Value::Int(64)),
                                ("X2", Value::Int(320)),
                                ("Y2", Value::Int(208)),
                            ],
                        );
                    }
                })?;
                samples.push(sample);
            }
            scene.check_sink("scene matrix")?;
            let first = samples[0];
            let last = samples[samples.len() - 1];
            let executed = last.executed.saturating_sub(first.executed);
            let versions = last.versions.saturating_sub(first.versions);
            checkpoint(&format!("{scene_name} {width}x{height}: {}", summary(&samples)));
            if versions == 0 {
                return Err(format!("{scene_name}: no versions were published"));
            }
            if executed == 0 && scene_name != "transition" {
                return Err(format!(
                    "{scene_name}: the sink executed nothing; every command fell back to the CPU kernel"
                ));
            }
        }
    }
    Ok(())
}

fn pool_watermark(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    let mut scene = Scene::gpu(ctx, 1280, 720)?;
    scene.publish(b"page", 1280, 720);
    scene.publish(b"big", 1920, 1080);
    let budget = std::fs::read_to_string("sdmc:/switch/euphoria/gpu-budget")
        .ok()
        .and_then(|text| text.trim().parse::<usize>().ok());
    if let Some(bytes) = budget {
        scene.renderer.set_gpu_budget(bytes);
        checkpoint(&format!("budget override {bytes} bytes"));
    }
    let mut samples = Vec::new();
    for index in 0..24u64 {
        let frame = index + 2;
        let name = format!("P{index}");
        let sample = scene.tick(frame, |scene| {
            scene.cg(frame, &name, "page", index as i64, None);
            scene.paint(
                frame,
                &name,
                COLOURS[(index % 4) as usize] + index as i64,
                SizeU32 {
                    width: 1280,
                    height: 720,
                },
            );
        })?;
        samples.push(sample);
    }
    let (bytes, cap) = scene.renderer.target_bytes();
    let surfaces = scene.renderer.surface_stats();
    let store = scene.state.borrow().surface_stats();
    let memory = scene.renderer.gpu_memory();
    let memory_cap = scene.renderer.gpu_memory_cap();
    checkpoint(&format!(
        "24 live 720p versions: gpu_total={} (targets={} surfaces={} textures={} sink={} readback={} text={} vertices={} text_uploads={}) of cap {memory_cap} pinned_groups={}",
        memory.total,
        memory.targets,
        memory.surfaces,
        memory.textures,
        memory.sink,
        memory.readback,
        memory.text,
        memory.vertices,
        memory.text_uploads,
        memory.unaccounted_groups
    ));
    if memory.total > memory_cap {
        return Err(format!(
            "gpu memory {} exceeds the budget sum {memory_cap}",
            memory.total
        ));
    }
    if memory.unaccounted_groups != 0 {
        return Err(format!(
            "{} bind group(s) still reference retired textures",
            memory.unaccounted_groups
        ));
    }
    let budgets = scene.renderer.gpu_budgets();
    checkpoint(&format!(
        "gpu budgets: targets={} renderer_surfaces={} sink_surfaces={} texture_store={} sink_inputs={} text_layers={} glyph_atlas={} idle_textures={} total={}",
        budgets.targets,
        budgets.renderer_surfaces,
        budgets.sink_surfaces,
        budgets.texture_store,
        budgets.sink_inputs,
        budgets.text_layers,
        budgets.glyph_atlas,
        budgets.idle_textures,
        budgets.total()
    ));
    let hal = crate::deko3d::memory_stats();
    checkpoint(&format!(
        "deko3d memblocks: image={}/{}B buffer={}/{}B code={}/{}B command={}/{}B descriptors=image{}/8192 sampler{}/2048 peak={}/{}B",
        hal.image_blocks,
        hal.image_bytes,
        hal.buffer_blocks,
        hal.buffer_bytes,
        hal.code_blocks,
        hal.code_bytes,
        hal.command_blocks,
        hal.command_bytes,
        hal.image_descriptors,
        hal.sampler_descriptors,
        hal.peak_blocks,
        hal.peak_bytes
    ));
    checkpoint(&format!(
        "24 live 720p versions: targets={bytes}/{cap} live_surfaces={} live_bytes={} pooled={} pending={} pinned_bytes={} installed_bytes={} {}",
        surfaces.live_surfaces,
        surfaces.live_bytes,
        surfaces.pooled,
        surfaces.pending,
        store.pinned_bytes,
        store.installed_bytes,
        summary(&samples)
    ));
    let mut released = Vec::new();
    for index in 0..24u64 {
        let frame = index + 40;
        let sample = scene.tick(frame, |scene| {
            scene.call(frame, "CGEND", &[("ID", text(&format!("P{index}")))]);
        })?;
        released.push(sample);
    }
    let (bytes, cap) = scene.renderer.target_bytes();
    let surfaces = scene.renderer.surface_stats();
    let store = scene.state.borrow().surface_stats();
    checkpoint(&format!(
        "after CGEND: targets={bytes}/{cap} live_surfaces={} live_bytes={} pooled={} pending={} pinned_bytes={} installed_bytes={} retired_after_fence={}",
        surfaces.live_surfaces,
        surfaces.live_bytes,
        surfaces.pooled,
        surfaces.pending,
        store.pinned_bytes,
        store.installed_bytes,
        released[released.len() - 1].retired.saturating_sub(released[0].retired)
    ));
    if budget.is_none() {
        scene.renderer.set_gpu_budget(4 * 1024 * 1024);
        let before = scene.sink_stats().executed;
        scene.tick(100, |scene| {
            scene.cg(100, "BIG", "big", 0, None);
            scene.paint(
                100,
                "BIG",
                0xff00_ff00,
                SizeU32 {
                    width: 1920,
                    height: 1080,
                },
            );
        })?;
        let executed = scene.sink_stats().executed.saturating_sub(before);
        let (size, pixels) = scene.pixels("BIG").ok_or("budget fallback lost the layer")?;
        let centre = (((size.height / 2) * size.width + size.width / 2) * 4) as usize;
        let green = pixels.get(centre..centre + 4) == Some(&[0, 255, 0, 255][..]);
        let (_, cap) = scene.renderer.target_bytes();
        checkpoint(&format!(
            "4 MiB budget (cap {cap}): sink executed delta={executed} cpu_fallback_centre_green={green}"
        ));
        if !green || executed != 0 {
            return Err("the budget fallback did not route the paint through the CPU kernel".into());
        }
        scene.renderer.set_gpu_budget(0);
    }
    Ok(())
}

const PROBE_TEXTURE: (u32, u32) = (456, 256);

const PROBE_BATCH: usize = 32;

const PROBE_DEFAULT_BLOCKS: usize = 256;

pub fn memblock_probe(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    let wanted = std::fs::read_to_string("sdmc:/switch/euphoria/gpu-probe")
        .ok()
        .and_then(|text| text.trim().parse::<usize>().ok())
        .unwrap_or(PROBE_DEFAULT_BLOCKS);
    let descriptor = wgpu::TextureDescriptor {
        texture_binding_view_dimension: None,
        label: Some("memblock probe"),
        size: wgpu::Extent3d {
            width: PROBE_TEXTURE.0,
            height: PROBE_TEXTURE.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: yu_render::wgpu::pipelines::TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    };
    let before = crate::deko3d::memory_stats();
    if ctx.backend != wgpu::Backend::Gl || before.code_blocks == 0 {
        checkpoint("memblock probe skipped: the context is not the deko3d HAL");
        return Ok(());
    }
    let mut previous = before;
    let mut textures = Vec::with_capacity(wanted);
    while textures.len() < wanted {
        let batch = PROBE_BATCH.min(wanted - textures.len());
        for _ in 0..batch {
            textures.push(ctx.device.create_texture(&descriptor));
        }
        let now = crate::deko3d::memory_stats();
        let grown = now.image_blocks.saturating_sub(before.image_blocks);
        if now.image_blocks < previous.image_blocks || grown > textures.len() + 1 {
            return Err(format!(
                "after {} probe textures the hal accounts {} new image blocks",
                textures.len(),
                grown
            ));
        }
        checkpoint(&format!(
            "probe sharing: {} textures in {} image blocks ({:.2} textures per block)",
            textures.len(),
            grown,
            textures.len() as f64 / grown.max(1) as f32 as f64
        ));
        checkpoint(&format!(
            "probe {} x {}x{} textures: image blocks={} bytes={} total blocks={} bytes={}",
            textures.len(),
            PROBE_TEXTURE.0,
            PROBE_TEXTURE.1,
            now.image_blocks,
            now.image_bytes,
            now.blocks(),
            now.bytes()
        ));
        previous = now;
    }
    drop(textures);
    let after = crate::deko3d::memory_stats();
    if after.image_blocks != before.image_blocks {
        return Err(format!(
            "the probe left {} image blocks behind",
            after.image_blocks.saturating_sub(before.image_blocks)
        ));
    }
    checkpoint(&format!(
        "probe released every block: peak={}/{}B now={}/{}B",
        previous.peak_blocks,
        previous.peak_bytes,
        after.blocks(),
        after.bytes()
    ));
    Ok(())
}

pub fn verify_surface_model(ctx: &GpuContext, mut checkpoint: impl FnMut(&str)) -> Result<(), String> {
    let steps: [(&str, Step); 7] = [
        ("parity", parity),
        ("text parity", text_parity),
        ("readback latency", readback_latency),
        ("read points per tick", read_points_per_tick),
        ("300-tick scene matrix", scene_matrix),
        ("pool watermark", pool_watermark),
        ("memblock probe", memblock_probe),
    ];
    for (name, step) in steps {
        checkpoint(&format!("surface check: {name}"));
        let mut lines = 0usize;
        step(ctx, &mut |line| {
            lines += 1;
            checkpoint(&format!("  {line}"));
        })
        .map_err(|error| format!("{name}: {error}"))?;
        if lines == 0 {
            checkpoint("  (no lines)");
        }
    }
    checkpoint("PASS surface model");
    Ok(())
}
