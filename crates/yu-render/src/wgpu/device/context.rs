use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::wgpu::device::AdapterSummary;
use crate::wgpu::device::DeviceOptions;
use crate::wgpu::device::backend_name;
use crate::wgpu::device::backends_name;
use crate::wgpu::device::code;
use crate::wgpu::device::record_device_error;
use crate::wgpu::device::select_adapter_by_name;

#[derive(Clone)]
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub adapter_info: AdapterSummary,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub backend: wgpu::Backend,
    pub text_storage: bool,
    pub metallib_dir: Option<std::path::PathBuf>,
    #[cfg(target_os = "windows")]
    pub dxil_dir: Option<std::path::PathBuf>,
    pub(crate) precompiled_disabled: std::sync::Arc<AtomicBool>,
    pub(crate) precompiled_modules: std::sync::Arc<std::sync::Mutex<Vec<PrecompiledEntry>>>,
    pub error_file: Option<std::path::PathBuf>,
}

impl GpuContext {
    pub fn new(options: &DeviceOptions) -> Result<Self, Diag> {
        let backends = options.backends.unwrap_or(wgpu::Backends::PRIMARY);
        let instance = match &options.instance {
            Some(instance) => instance.clone(),
            None => {
                let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
                descriptor.backends = backends;
                #[cfg(target_os = "windows")]
                if backends.contains(wgpu::Backends::DX12) {
                    if let Some(dxc_path) = options.dxc_compiler_path.as_ref() {
                        descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::DynamicDxc {
                            dxc_path: dxc_path.to_string_lossy().into_owned(),
                        };
                    } else {
                        descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
                    }
                }
                wgpu::Instance::new(descriptor)
            }
        };

        let adapter = if let Some(wanted) = options.adapter_name.as_deref() {
            select_adapter_by_name(&instance, backends, wanted)?
        } else {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: options.power_preference,
                force_fallback_adapter: options.force_fallback_adapter,
                compatible_surface: None,
                apply_limit_buckets: false,
            }))
            .map_err(|err| {
                Diag::fatal(code::ADAPTER_UNAVAILABLE, Boundary::Platform).with_detail(format!(
                    "request_adapter failed (backends={}): {err}",
                    backends_name(backends)
                ))
            })?
        };

        let info = adapter.get_info();
        let adapter_info = AdapterSummary::from_info(&info);

        let format_flags = adapter
            .get_texture_format_features(wgpu::TextureFormat::Rgba8Unorm)
            .flags;
        let text_storage = format_flags.contains(wgpu::TextureFormatFeatureFlags::STORAGE_READ_WRITE);
        let mut features = if text_storage {
            adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        } else {
            wgpu::Features::empty()
        };
        if cfg!(not(target_os = "horizon")) && adapter.features().contains(wgpu::Features::PASSTHROUGH_SHADERS) {
            features |= wgpu::Features::PASSTHROUGH_SHADERS;
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("yu-backend-wgpu device"),
            default_queue: wgpu::QueueDescriptor { label: None },
            required_features: features,
            required_limits: options.limits.clone(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|err| {
            Diag::fatal(code::DEVICE, Boundary::Platform).with_detail(format!(
                "request_device failed (adapter={} backend={}): {err}",
                info.name,
                backend_name(info.backend)
            ))
        })?;

        let uncaptured_error_file = options.error_file.clone();
        device.on_uncaptured_error(std::sync::Arc::new(move |error: wgpu::Error| {
            log::error!(target: "yu-render", "[wgpu] uncaptured error: {error:?}");
            record_device_error(uncaptured_error_file.as_deref(), &format!("{error:?}"));
        }));
        let lost_error_file = options.error_file.clone();
        device.set_device_lost_callback(move |reason, message| {
            let detail = format!("wgpu device lost ({reason:?}): {message}");
            log::error!(target: "yu-render", "{detail}");
            record_device_error(lost_error_file.as_deref(), &detail);
        });

        Ok(Self {
            instance,
            adapter,
            adapter_info,
            device,
            queue,
            backend: info.backend,
            text_storage,
            metallib_dir: None,
            #[cfg(target_os = "windows")]
            dxil_dir: None,
            precompiled_disabled: std::sync::Arc::new(AtomicBool::new(false)),
            precompiled_modules: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            error_file: options.error_file.clone(),
        })
    }

    pub(crate) fn max_texture_dimension_2d(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    pub(crate) fn check_dimensions(&self, width: u32, height: u32, what: &str) -> Result<(), Diag> {
        if width == 0 || height == 0 {
            let detail = format!("{what} size {width}x{height}; cannot create the GPU target");

            log::warn!(target: "yu-render", "[wgpu] {detail}");
            return Err(Diag::fatal(code::TARGET, Boundary::Platform).with_detail(detail));
        }
        let max = self.max_texture_dimension_2d();
        if width > max || height > max {
            let detail = format!("{what} size {width}x{height} exceeds max_texture_dimension_2d={max}");
            log::warn!(target: "yu-render", "[wgpu] {detail}");
            return Err(Diag::fatal(code::LIMIT, Boundary::Platform).with_detail(detail));
        }
        Ok(())
    }

    pub(crate) fn checked_oom<T>(&self, what: &str, f: impl FnOnce() -> T) -> Result<T, Diag> {
        let oom = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let value = f();
        let validation_error = pollster::block_on(validation.pop());
        let oom_error = pollster::block_on(oom.pop());
        if let Some(error) = validation_error {
            let detail = format!("{what}: {error}");
            log::warn!(target: "yu-render", "[wgpu] creation failed: {detail}");
            record_device_error(self.error_file.as_deref(), &detail);
            return Err(Diag::fatal(code::TARGET, Boundary::Platform).with_detail(detail));
        }
        if let Some(error) = oom_error {
            let detail = format!("{what}: {error}");
            log::warn!(target: "yu-render", "[wgpu] allocation failed: {detail}");
            record_device_error(self.error_file.as_deref(), &detail);
            return Err(Diag::fatal(code::TARGET, Boundary::Platform).with_detail(detail));
        }
        Ok(value)
    }

    pub(crate) fn checked<T>(&self, code: &'static str, what: &str, f: impl FnOnce() -> T) -> Result<T, Diag> {
        let guard = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let value = f();
        match pollster::block_on(guard.pop()) {
            Some(err) => {
                let detail = format!("{what} rejected by wgpu: {err}");
                log::warn!(target: "yu-render", "[wgpu] {detail}");
                record_device_error(self.error_file.as_deref(), &detail);
                Err(Diag::fatal(code, Boundary::Platform).with_detail(detail))
            }
            None => Ok(value),
        }
    }
}

#[derive(Clone)]
pub(crate) struct PrecompiledEntry {
    pub base: wgpu::ShaderModule,
    pub key_suffix: Option<u32>,
    pub entry_name: String,
    pub module: wgpu::ShaderModule,
}

impl GpuContext {
    pub fn create_shader_module(&self, label: &str, wgsl: &str) -> wgpu::ShaderModule {
        self.create_shader_module_inner(label, wgsl, None)
    }

    fn create_shader_module_inner(&self, label: &str, wgsl: &str, key_suffix: Option<u32>) -> wgpu::ShaderModule {
        let _ = key_suffix;
        let base = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        #[cfg(target_os = "windows")]
        if let Some(dir) = self.dxil_dir.as_ref().filter(|_| self.backend == wgpu::Backend::Dx12) {
            let hash = crate::wgpu::device::fnv1a_hex(wgsl);
            let stem = match key_suffix {
                Some(src_mode) => format!("{hash}_src{src_mode}"),
                None => hash.clone(),
            };
            let mut stems = vec![(stem, key_suffix)];
            if key_suffix.is_none() && label.contains("quad") {
                for mode in crate::wgpu::pipelines::QUAD_SRC_MODES {
                    stems.push((format!("{hash}_src{mode}"), Some(mode)));
                }
            }
            for (stem, ks) in stems {
                if let Ok(list) = std::fs::read_to_string(dir.join(format!("{stem}.entries"))) {
                    let mut collected = Vec::new();
                    for line in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        let Some(name) = parts.first().copied() else { continue };
                        let wg = if parts.len() >= 4 {
                            (
                                parts[1].parse::<u32>().unwrap_or(1),
                                parts[2].parse::<u32>().unwrap_or(1),
                                parts[3].parse::<u32>().unwrap_or(1),
                            )
                        } else {
                            (1, 1, 1)
                        };
                        if let Some(module) =
                            crate::dxil_precompiled::load_entry_module(&self.device, dir, label, &stem, name, wg)
                        {
                            collected.push((name.to_string(), module));
                        }
                    }
                    if !collected.is_empty() {
                        log::debug!(target: "yu-render", "loaded precompiled DXIL shader {stem} ({})", collected.len());
                        let mut guard = self.precompiled_modules.lock().unwrap_or_else(|e| e.into_inner());
                        for (entry_name, module) in collected {
                            guard.push(PrecompiledEntry {
                                base: base.clone(),
                                key_suffix: ks,
                                entry_name,
                                module,
                            });
                        }
                    }
                }
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(dir) = self.metallib_dir.as_ref() {
            let hash = crate::wgpu::device::fnv1a_hex(wgsl);
            let stem = match key_suffix {
                Some(src_mode) => format!("{hash}_src{src_mode}"),
                None => hash.clone(),
            };
            let mut stems = vec![(stem, key_suffix)];
            if key_suffix.is_none() && label.contains("quad") {
                for mode in crate::wgpu::pipelines::QUAD_SRC_MODES {
                    stems.push((format!("{hash}_src{mode}"), Some(mode)));
                }
            }
            for (stem, ks) in stems {
                if let Ok(list) = std::fs::read_to_string(dir.join(format!("{stem}.entries"))) {
                    let mut collected = Vec::new();
                    for line in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        let Some(name) = parts.first().copied() else { continue };
                        let wg = if parts.len() >= 4 {
                            (
                                parts[1].parse::<u32>().unwrap_or(1),
                                parts[2].parse::<u32>().unwrap_or(1),
                                parts[3].parse::<u32>().unwrap_or(1),
                            )
                        } else {
                            (1, 1, 1)
                        };
                        if let Some(module) =
                            crate::metal_precompiled::load_entry_module(&self.device, dir, label, &stem, name, wg)
                        {
                            collected.push((name.to_string(), module));
                        }
                    }
                    if !collected.is_empty() {
                        log::debug!(target: "yu-render", "loaded precompiled Metal shader {stem} ({})", collected.len());
                        let mut guard = self.precompiled_modules.lock().unwrap_or_else(|e| e.into_inner());
                        for (entry_name, module) in collected {
                            guard.push(PrecompiledEntry {
                                base: base.clone(),
                                key_suffix: ks,
                                entry_name,
                                module,
                            });
                        }
                    }
                }
            }
        }
        base
    }

    fn remap_module(
        &self,
        module: &wgpu::ShaderModule,
        entry_point: &str,
        constants: &[(&str, f64)],
    ) -> wgpu::ShaderModule {
        let key_suffix = constants.iter().find(|(k, _)| *k == "SRC_MODE").map(|(_, v)| *v as u32);
        if self.precompiled_disabled.load(Ordering::Relaxed) {
            return module.clone();
        }
        let guard = self.precompiled_modules.lock().unwrap_or_else(|e| e.into_inner());
        for entry in guard.iter() {
            if &entry.base == module && entry.entry_name == entry_point && entry.key_suffix == key_suffix {
                return entry.module.clone();
            }
        }
        module.clone()
    }

    fn with_pipeline_scopes<T>(&self, f: impl FnOnce() -> T) -> (T, Option<wgpu::Error>) {
        let oom = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal = self.device.push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let value = f();
        let validation_error = pollster::block_on(validation.pop());
        let internal_error = pollster::block_on(internal.pop());
        let oom_error = pollster::block_on(oom.pop());
        (value, validation_error.or(internal_error).or(oom_error))
    }

    pub(crate) fn is_precompiled_only(&self) -> bool {
        self.adapter_info.driver == "deko3d"
    }

    pub(crate) fn create_render_pipeline(
        &self,
        orig: &wgpu::RenderPipelineDescriptor<'_>,
    ) -> Result<wgpu::RenderPipeline, Diag> {
        self.with_remap_render(orig, |mapped| {
            let (pipeline, error) = self.with_pipeline_scopes(|| self.device.create_render_pipeline(mapped));
            let Some(first_error) = error else {
                return Ok(pipeline);
            };
            let precompiled = mapped.vertex.module != orig.vertex.module
                || orig
                    .fragment
                    .as_ref()
                    .zip(mapped.fragment.as_ref())
                    .is_some_and(|(o, m)| m.module != o.module);
            let label = orig.label.unwrap_or("render pipeline");
            if precompiled {
                if self.is_precompiled_only() {
                    log::warn!(
                        target: "yu-render",
                        "precompiled render pipeline failed ({label}); trying original module without disabling precompiled set: {first_error}"
                    );
                    let (fallback, fallback_error) = self
                        .with_pipeline_scopes(|| with_expected_precompiled_panic(|| self.device.create_render_pipeline(orig)));
                    if fallback_error.is_none() {
                        return Ok(fallback);
                    }
                    let fallback_detail = fallback_error.map_or_else(String::new, |e| e.to_string());
                    return Err(Diag::recoverable(code::TARGET, Boundary::Platform).with_detail(format!(
                        "{label}: precompiled pipeline failed ({first_error}); fallback failed ({fallback_detail})"
                    )));
                }
                self.precompiled_disabled.store(true, Ordering::Relaxed);
                log::error!(
                    target: "yu-render",
                    "precompiled shader pipeline failed; disabling precompiled shaders and retrying WGSL: {label} ({first_error})"
                );
                let (fallback, fallback_error) = self
                    .with_pipeline_scopes(|| with_expected_precompiled_panic(|| self.device.create_render_pipeline(orig)));
                if let Some(fallback_error) = fallback_error {
                    return Err(Diag::recoverable(code::TARGET, Boundary::Platform)
                        .with_detail(format!("{label}: {fallback_error}")));
                }
                return Ok(fallback);
            }
            Err(Diag::recoverable(code::TARGET, Boundary::Platform).with_detail(format!("{label}: {first_error}")))
        })
    }

    pub fn create_compute_pipeline(
        &self,
        orig: &wgpu::ComputePipelineDescriptor<'_>,
    ) -> Result<wgpu::ComputePipeline, Diag> {
        self.with_remap_compute(orig, |mapped| {
            let (pipeline, error) = self.with_pipeline_scopes(|| self.device.create_compute_pipeline(mapped));
            let Some(first_error) = error else {
                return Ok(pipeline);
            };
            let precompiled = mapped.module != orig.module;
            let label = orig.label.unwrap_or("compute pipeline");
            if precompiled {
                if self.is_precompiled_only() {
                    log::warn!(
                        target: "yu-render",
                        "precompiled compute pipeline failed ({label}); trying original module without disabling precompiled set: {first_error}"
                    );
                    let (fallback, fallback_error) = self
                        .with_pipeline_scopes(|| with_expected_precompiled_panic(|| self.device.create_compute_pipeline(orig)));
                    if fallback_error.is_none() {
                        return Ok(fallback);
                    }
                    let fallback_detail = fallback_error.map_or_else(String::new, |e| e.to_string());
                    return Err(Diag::recoverable(code::TARGET, Boundary::Platform).with_detail(format!(
                        "{label}: precompiled pipeline failed ({first_error}); fallback failed ({fallback_detail})"
                    )));
                }
                self.precompiled_disabled.store(true, Ordering::Relaxed);
                log::error!(
                    target: "yu-render",
                    "precompiled compute pipeline failed; disabling precompiled shaders and retrying WGSL: {label} ({first_error})"
                );
                let (fallback, fallback_error) = self
                    .with_pipeline_scopes(|| with_expected_precompiled_panic(|| self.device.create_compute_pipeline(orig)));
                if let Some(fallback_error) = fallback_error {
                    return Err(Diag::recoverable(code::TARGET, Boundary::Platform)
                        .with_detail(format!("{label}: {fallback_error}")));
                }
                return Ok(fallback);
            }
            Err(Diag::recoverable(code::TARGET, Boundary::Platform).with_detail(format!("{label}: {first_error}")))
        })
    }

    fn with_remap_render<R>(
        &self,
        desc: &wgpu::RenderPipelineDescriptor<'_>,
        f: impl FnOnce(&wgpu::RenderPipelineDescriptor<'_>) -> R,
    ) -> R {
        let v_mod = self.remap_module(
            desc.vertex.module,
            desc.vertex.entry_point.unwrap_or(""),
            desc.vertex.compilation_options.constants,
        );
        let f_mod = desc.fragment.as_ref().map(|frag| {
            self.remap_module(
                frag.module,
                frag.entry_point.unwrap_or(""),
                frag.compilation_options.constants,
            )
        });
        let new_desc = wgpu::RenderPipelineDescriptor {
            label: desc.label,
            layout: desc.layout,
            vertex: wgpu::VertexState {
                module: &v_mod,
                entry_point: desc.vertex.entry_point,
                compilation_options: desc.vertex.compilation_options.clone(),
                buffers: desc.vertex.buffers,
            },
            primitive: desc.primitive,
            depth_stencil: desc.depth_stencil.clone(),
            multisample: desc.multisample,
            fragment: desc.fragment.as_ref().and_then(|frag| {
                f_mod.as_ref().map(|m| wgpu::FragmentState {
                    module: m,
                    entry_point: frag.entry_point,
                    compilation_options: frag.compilation_options.clone(),
                    targets: frag.targets,
                })
            }),
            multiview_mask: desc.multiview_mask,
            cache: desc.cache,
        };
        f(&new_desc)
    }

    fn with_remap_compute<R>(
        &self,
        desc: &wgpu::ComputePipelineDescriptor<'_>,
        f: impl FnOnce(&wgpu::ComputePipelineDescriptor<'_>) -> R,
    ) -> R {
        let c_mod = self.remap_module(
            desc.module,
            desc.entry_point.unwrap_or(""),
            desc.compilation_options.constants,
        );
        let new_desc = wgpu::ComputePipelineDescriptor {
            label: desc.label,
            layout: desc.layout,
            module: &c_mod,
            entry_point: desc.entry_point,
            compilation_options: desc.compilation_options.clone(),
            cache: desc.cache,
        };
        f(&new_desc)
    }
}

thread_local! {
    static SUPPRESS_PRECOMPILED_PANIC_HOOK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn with_expected_precompiled_panic<R>(f: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            SUPPRESS_PRECOMPILED_PANIC_HOOK.with(|c| c.set(c.get().saturating_sub(1)));
        }
    }
    SUPPRESS_PRECOMPILED_PANIC_HOOK.with(|c| c.set(c.get().saturating_add(1)));
    let _guard = Reset;
    f()
}

pub fn suppress_precompiled_panic_hook_active() -> bool {
    SUPPRESS_PRECOMPILED_PANIC_HOOK.with(|c| c.get()) > 0
}
