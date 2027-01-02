mod memblock_probe;
mod parity;
mod pool_watermark;
mod readback;
mod scene_matrix;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

pub use memblock_probe::memblock_probe;
use parity::parity;
use parity::text_parity;
use pool_watermark::pool_watermark;
use readback::read_points_per_tick;
use readback::readback_latency;
use scene_matrix::scene_matrix;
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
    keepalive: Vec<yu_gfx::Pixels>,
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
        let pixels = yu_gfx::Pixels::new(yu_gfx::surface::Texture { width, height, rgba });
        let mut state = self.state.borrow_mut();
        state.assets.resident_assets().publish(Rc::from(key), &pixels);
        state.set_asset_size(key, SizeU32 { width, height });
        drop(state);
        self.renderer
            .textures_mut()
            .insert_rgba(key, width, height, pixels.get().rgba.clone());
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
        let store = self.state.borrow().surfaces.surface_stats();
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
