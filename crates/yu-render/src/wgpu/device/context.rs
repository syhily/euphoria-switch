use yu_diag::Boundary;
use yu_diag::Diag;
use yu_shader::backend::Target;
use yu_shader::plan;
use yu_shader::plan::Program;
use yu_shader::plan::StageVariant;

use crate::wgpu::device::ADAPTER_UNAVAILABLE;
use crate::wgpu::device::AdapterSummary;
use crate::wgpu::device::DEVICE;
use crate::wgpu::device::DeviceOptions;
use crate::wgpu::device::LIMIT;
use crate::wgpu::device::PIPELINE;
use crate::wgpu::device::TARGET;
use crate::wgpu::device::backend_name;
use crate::wgpu::device::backends_name;
use crate::wgpu::device::flights::Flights;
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
    pub dxil_dir: Option<std::path::PathBuf>,
    pub spv_dir: Option<std::path::PathBuf>,
    pub error_file: Option<std::path::PathBuf>,
    pub(crate) flights: std::sync::Arc<Flights>,
}

impl GpuContext {
    pub fn drain(&self) {
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
    }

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
                Diag::fatal(ADAPTER_UNAVAILABLE, Boundary::Platform).with_detail(format!(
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
            Diag::fatal(DEVICE, Boundary::Platform).with_detail(format!(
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
            dxil_dir: None,
            spv_dir: std::env::var_os("YU_SPV_DIR").map(std::path::PathBuf::from),
            error_file: options.error_file.clone(),
            flights: std::sync::Arc::default(),
        })
    }

    pub(crate) fn max_texture_dimension_2d(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    pub(crate) fn check_dimensions(&self, width: u32, height: u32, what: &str) -> Result<(), Diag> {
        if width == 0 || height == 0 {
            let detail = format!("{what} size {width}x{height}; cannot create the GPU target");

            log::warn!(target: "yu-render", "[wgpu] {detail}");
            return Err(Diag::fatal(TARGET, Boundary::Platform).with_detail(detail));
        }
        let max = self.max_texture_dimension_2d();
        if width > max || height > max {
            let detail = format!("{what} size {width}x{height} exceeds max_texture_dimension_2d={max}");
            log::warn!(target: "yu-render", "[wgpu] {detail}");
            return Err(Diag::fatal(LIMIT, Boundary::Platform).with_detail(detail));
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
            return Err(Diag::fatal(TARGET, Boundary::Platform).with_detail(detail));
        }
        if let Some(error) = oom_error {
            let detail = format!("{what}: {error}");
            log::warn!(target: "yu-render", "[wgpu] allocation failed: {detail}");
            record_device_error(self.error_file.as_deref(), &detail);
            return Err(Diag::fatal(TARGET, Boundary::Platform).with_detail(detail));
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
pub struct ProgramModules {
    pub base: wgpu::ShaderModule,
    stages: Vec<(&'static StageVariant, wgpu::ShaderModule)>,
}

impl ProgramModules {
    pub fn precompiled(&self, variant: &'static StageVariant) -> Option<&wgpu::ShaderModule> {
        self.stages
            .iter()
            .find(|(planned, _)| std::ptr::eq(*planned, variant))
            .map(|(_, module)| module)
    }

    pub fn stage(&self, variant: &'static StageVariant) -> &wgpu::ShaderModule {
        self.precompiled(variant).unwrap_or(&self.base)
    }
}

impl GpuContext {
    pub fn create_program_shader_module(&self, program: Program) -> ProgramModules {
        let spec = plan::program_spec(program);
        let label = format!("yu-backend-wgpu {}", spec.name);
        let base = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(&label),
            source: wgpu::ShaderSource::Wgsl(spec.wgsl.into()),
        });
        let mut modules = ProgramModules {
            base,
            stages: Vec::new(),
        };
        let target = match self.backend {
            wgpu::Backend::Dx12 => self.dxil_dir.clone().map(|dir| (dir, Target::Hlsl)),
            wgpu::Backend::Metal => self.metallib_dir.clone().map(|dir| (dir, Target::Msl)),
            wgpu::Backend::Vulkan => self.spv_dir.clone().map(|dir| (dir, Target::Spirv)),
            _ => None,
        };
        let Some((dir, kind)) = target else {
            return modules;
        };
        let report = crate::precompiled::load_program(&self.device, &dir, kind, program);
        let loaded = report.loaded.len();
        modules
            .stages
            .extend(report.loaded.into_iter().map(|stage| (stage.variant, stage.module)));
        if !report.missing.is_empty() {
            let missing: Vec<String> = report
                .missing
                .iter()
                .map(|variant| format!("{}{:?}", variant.entry, variant.constants))
                .collect();
            log::warn!(
                target: "yu-render",
                "precompiled {} set for {label}: loaded {loaded}, missing {} stage(s): {}",
                kind.name(),
                missing.len(),
                missing.join(", ")
            );
        }
        if let Some(hash) = report.plan_hash.as_deref()
            && hash != plan::plan_hash()
        {
            log::warn!(
                target: "yu-render",
                "precompiled {} set was built from plan {hash}, this binary is plan {}",
                kind.name(),
                plan::plan_hash()
            );
        }
        if loaded > 0 {
            log::debug!(
                target: "yu-render",
                "loaded {loaded} precompiled {} stages for {label} (plan {})",
                kind.name(),
                report.plan_hash.as_deref().unwrap_or("unversioned")
            );
        }
        modules
    }

    pub(crate) fn is_precompiled_only(&self) -> bool {
        self.adapter_info.driver == "deko3d"
    }

    pub(crate) fn retry_without_precompiled<T>(
        &self,
        label: &str,
        first: Diag,
        fallback: impl FnOnce() -> Result<T, Diag>,
    ) -> Result<T, Diag> {
        let detail = format!("precompiled {label} failed ({first}); retrying the WGSL module");
        if self.is_precompiled_only() {
            log::warn!(target: "yu-render", "{detail}");
        } else {
            log::error!(target: "yu-render", "{detail}");
        }
        fallback().map_err(|fallback| {
            Diag::recoverable(PIPELINE, Boundary::Platform).with_detail(format!(
                "{label}: precompiled pipeline failed ({first}); fallback failed ({fallback})"
            ))
        })
    }

    pub(crate) fn create_render_pipeline(
        &self,
        desc: &wgpu::RenderPipelineDescriptor<'_>,
    ) -> Result<wgpu::RenderPipeline, Diag> {
        self.pipeline_result(desc.label.unwrap_or("render pipeline"), || {
            self.device.create_render_pipeline(desc)
        })
    }

    pub(crate) fn create_render_pipeline_fallback(
        &self,
        desc: &wgpu::RenderPipelineDescriptor<'_>,
    ) -> Result<wgpu::RenderPipeline, Diag> {
        self.pipeline_result(desc.label.unwrap_or("render pipeline"), || {
            with_expected_precompiled_panic_hook(|| self.device.create_render_pipeline(desc))
        })
    }

    pub fn create_compute_pipeline(
        &self,
        desc: &wgpu::ComputePipelineDescriptor<'_>,
    ) -> Result<wgpu::ComputePipeline, Diag> {
        self.pipeline_result(desc.label.unwrap_or("compute pipeline"), || {
            self.device.create_compute_pipeline(desc)
        })
    }

    pub(crate) fn create_compute_pipeline_fallback(
        &self,
        desc: &wgpu::ComputePipelineDescriptor<'_>,
    ) -> Result<wgpu::ComputePipeline, Diag> {
        self.pipeline_result(desc.label.unwrap_or("compute pipeline"), || {
            with_expected_precompiled_panic_hook(|| self.device.create_compute_pipeline(desc))
        })
    }

    fn pipeline_result<T>(&self, label: &str, create: impl FnOnce() -> T) -> Result<T, Diag> {
        let (value, error) = self.with_pipeline_scopes(create);
        match error {
            Some(error) => {
                Err(Diag::recoverable(PIPELINE, Boundary::Platform).with_detail(format!("{label}: {error}")))
            }
            None => Ok(value),
        }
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
}

thread_local! {
    static SUPPRESS_PRECOMPILED_PANIC_HOOK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn with_expected_precompiled_panic_hook<R>(f: impl FnOnce() -> R) -> R {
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
