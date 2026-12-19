use yu_diag::Boundary;
use yu_diag::Diag;

use crate::wgpu::device::AdapterSummary;
use crate::wgpu::device::DeviceOptions;
use crate::wgpu::device::backend_name;
use crate::wgpu::device::backends_name;
use crate::wgpu::device::code;
use crate::wgpu::device::record_horizon_error;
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
}

impl GpuContext {
    pub fn new(options: &DeviceOptions) -> Result<Self, Diag> {
        let backends = options.backends.unwrap_or(wgpu::Backends::PRIMARY);
        #[cfg(target_os = "horizon")]
        let instance = yu_backend_deko3d::into_wgpu_instance(yu_backend_deko3d::Instance);
        #[cfg(not(target_os = "horizon"))]
        let instance = {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = backends;
            wgpu::Instance::new(descriptor)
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
        let features = if text_storage {
            adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        } else {
            wgpu::Features::empty()
        };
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

        device.on_uncaptured_error(std::sync::Arc::new(|error: wgpu::Error| {
            log::error!(target: "yu-render", "[wgpu] uncaptured error: {error:?}");
            #[cfg(target_os = "horizon")]
            {
                let _ = std::fs::create_dir_all("sdmc:/switch/euphoria");
                let _ = std::fs::write("sdmc:/switch/euphoria/error.txt", format!("{error:?}"));
            }
        }));

        Ok(Self {
            instance,
            adapter,
            adapter_info,
            device,
            queue,
            backend: info.backend,
            text_storage,
        })
    }

    pub fn max_texture_dimension_2d(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    pub fn check_dimensions(&self, width: u32, height: u32, what: &str) -> Result<(), Diag> {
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

    pub fn checked_oom<T>(&self, what: &str, f: impl FnOnce() -> T) -> Result<T, Diag> {
        let oom = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let value = f();
        let validation_error = pollster::block_on(validation.pop());
        let oom_error = pollster::block_on(oom.pop());
        if let Some(error) = validation_error {
            let detail = format!("{what}: {error}");
            log::warn!(target: "yu-render", "[wgpu] creation failed: {detail}");
            record_horizon_error(&detail);
            return Err(Diag::fatal(code::TARGET, Boundary::Platform).with_detail(detail));
        }
        if let Some(error) = oom_error {
            let detail = format!("{what}: {error}");
            log::warn!(target: "yu-render", "[wgpu] allocation failed: {detail}");
            record_horizon_error(&detail);
            return Err(Diag::fatal(code::TARGET, Boundary::Platform).with_detail(detail));
        }
        Ok(value)
    }

    pub fn checked<T>(&self, code: &'static str, what: &str, f: impl FnOnce() -> T) -> Result<T, Diag> {
        let guard = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let value = f();
        match pollster::block_on(guard.pop()) {
            Some(err) => {
                let detail = format!("{what} rejected by wgpu: {err}");
                log::warn!(target: "yu-render", "[wgpu] {detail}");
                record_horizon_error(&detail);
                Err(Diag::fatal(code, Boundary::Platform).with_detail(detail))
            }
            None => Ok(value),
        }
    }
}
