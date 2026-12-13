use yu_log::{Boundary, Diag};

pub mod code {

    pub const ADAPTER_UNAVAILABLE: &str = "platform.gpu.adapter_unavailable";

    pub const DEVICE: &str = "platform.gpu.device";

    pub const LIMIT: &str = "platform.gpu.limit";

    pub const TARGET: &str = "platform.gpu.target";

    pub const READBACK: &str = "platform.gpu.readback";
}

#[derive(Clone, Debug)]
pub struct DeviceOptions {
    pub backends: Option<wgpu::Backends>,

    pub power_preference: wgpu::PowerPreference,

    pub adapter_name: Option<String>,

    pub force_fallback_adapter: bool,

    pub limits: wgpu::Limits,

    pub display: Option<AndroidNdkDisplay>,
}

impl Default for DeviceOptions {
    fn default() -> Self {
        Self {
            backends: None,
            power_preference: wgpu::PowerPreference::HighPerformance,
            adapter_name: None,
            force_fallback_adapter: false,
            limits: wgpu::Limits::default(),
            display: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterSummary {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
    pub vendor: u32,
    pub device: u32,
}

impl AdapterSummary {
    fn from_info(info: &wgpu::AdapterInfo) -> Self {
        Self {
            name: info.name.clone(),
            backend: backend_name(info.backend).to_string(),
            device_type: device_type_name(info.device_type).to_string(),
            driver: info.driver.clone(),
            driver_info: info.driver_info.clone(),
            vendor: info.vendor,
            device: info.device,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GpuBackend {
    #[default]
    Auto,

    Primary,
    Dx12,
    Vulkan,

    Gl,

    All,
}

impl GpuBackend {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "primary" => Ok(Self::Primary),
            "dx12" | "d3d12" => Ok(Self::Dx12),
            "vulkan" => Ok(Self::Vulkan),
            "gl" | "gles" => Ok(Self::Gl),
            "all" => Ok(Self::All),
            other => Err(format!(
                "gpu_backend accepts only auto|primary|dx12|vulkan|gl|gles|all, got `{other}`"
            )),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Primary => "primary",
            Self::Dx12 => "dx12",
            Self::Vulkan => "vulkan",
            Self::Gl => "gl",
            Self::All => "all",
        }
    }

    pub const fn backends(self) -> Option<wgpu::Backends> {
        match self {
            Self::Auto => None,
            Self::Primary => Some(wgpu::Backends::PRIMARY),
            Self::Dx12 => Some(wgpu::Backends::DX12),
            Self::Vulkan => Some(wgpu::Backends::VULKAN),
            Self::Gl => Some(wgpu::Backends::GL),
            Self::All => Some(wgpu::Backends::all()),
        }
    }

    pub fn ladder(self) -> Vec<(&'static str, wgpu::Backends)> {
        if let Some(backends) = self.backends() {
            return vec![(self.as_str(), backends)];
        }
        #[cfg(target_os = "android")]
        {
            Self::android_auto_ladder()
        }
        #[cfg(not(target_os = "android"))]
        {
            vec![("primary", wgpu::Backends::PRIMARY)]
        }
    }

    #[cfg(any(target_os = "android", test))]
    fn android_auto_ladder() -> Vec<(&'static str, wgpu::Backends)> {
        vec![
            ("vulkan", wgpu::Backends::VULKAN),
            ("gles", wgpu::Backends::GL),
        ]
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidNdkDisplay;

impl raw_window_handle::HasDisplayHandle for AndroidNdkDisplay {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::android())
    }
}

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

impl std::fmt::Debug for GpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuContext")
            .field("adapter", &self.adapter_info.name)
            .field("backend", &self.backend)
            .field("text_storage", &self.text_storage)
            .finish()
    }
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
        let text_storage =
            format_flags.contains(wgpu::TextureFormatFeatureFlags::STORAGE_READ_WRITE);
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
            let detail =
                format!("{what} size {width}x{height} exceeds max_texture_dimension_2d={max}");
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

    pub fn checked<T>(
        &self,
        code: &'static str,
        what: &str,
        f: impl FnOnce() -> T,
    ) -> Result<T, Diag> {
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

fn record_horizon_error(_detail: &str) {
    #[cfg(target_os = "horizon")]
    {
        let _ = std::fs::create_dir_all("sdmc:/switch/euphoria");
        let _ = std::fs::write("sdmc:/switch/euphoria/error.txt", _detail);
    }
}

fn select_adapter_by_name(
    instance: &wgpu::Instance,
    backends: wgpu::Backends,
    wanted: &str,
) -> Result<wgpu::Adapter, Diag> {
    let wanted_lower = wanted.to_ascii_lowercase();
    let adapters = pollster::block_on(instance.enumerate_adapters(backends));
    let mut available = Vec::with_capacity(adapters.len());
    for adapter in adapters {
        let info = adapter.get_info();
        let display = format!("{} [{}]", info.name, backend_name(info.backend));
        if info.name.to_ascii_lowercase().contains(&wanted_lower) {
            return Ok(adapter);
        }
        available.push(display);
    }
    available.sort();
    Err(
        Diag::fatal(code::ADAPTER_UNAVAILABLE, Boundary::Platform).with_detail(format!(
            "no adapter whose name contains {wanted:?}; available: {}",
            if available.is_empty() {
                "(none)".to_string()
            } else {
                available.join(", ")
            }
        )),
    )
}

pub fn backend_name(backend: wgpu::Backend) -> &'static str {
    match backend {
        wgpu::Backend::Noop => "noop",
        wgpu::Backend::Vulkan => "vulkan",
        wgpu::Backend::Metal => "metal",
        wgpu::Backend::Dx12 => "dx12",
        wgpu::Backend::Gl => "gl",
        wgpu::Backend::BrowserWebGpu => "browser_webgpu",
    }
}

fn device_type_name(device_type: wgpu::DeviceType) -> &'static str {
    match device_type {
        wgpu::DeviceType::Other => "other",
        wgpu::DeviceType::IntegratedGpu => "integrated_gpu",
        wgpu::DeviceType::DiscreteGpu => "discrete_gpu",
        wgpu::DeviceType::VirtualGpu => "virtual_gpu",
        wgpu::DeviceType::Cpu => "cpu",
    }
}

fn backends_name(backends: wgpu::Backends) -> &'static str {
    if backends == wgpu::Backends::PRIMARY {
        "primary"
    } else if backends == wgpu::Backends::all() {
        "all"
    } else if backends == wgpu::Backends::DX12 {
        "dx12"
    } else if backends == wgpu::Backends::VULKAN {
        "vulkan"
    } else if backends == wgpu::Backends::GL {
        "gl"
    } else {
        "custom"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_backend_accepts_both_legacy_value_sets() {
        for value in ["dx12", "d3d12", "vulkan", "gl", "gles", "primary", "all"] {
            assert!(
                GpuBackend::parse(value).is_ok(),
                "`{value}` should be accepted"
            );
        }

        for value in ["auto", "gles", "gl", "vulkan"] {
            assert!(
                GpuBackend::parse(value).is_ok(),
                "`{value}` should be accepted"
            );
        }
        assert_eq!(GpuBackend::parse(""), Ok(GpuBackend::Auto));
        assert_eq!(GpuBackend::parse(" GLES "), Ok(GpuBackend::Gl));
    }

    #[test]
    fn gpu_backend_rejects_unknown_with_single_message() {
        let error = GpuBackend::parse("metal").unwrap_err();
        assert!(
            error.contains("auto|primary|dx12"),
            "the message must list everything: {error}"
        );
    }

    #[test]
    fn gpu_backend_roundtrips_through_as_str() {
        for backend in [
            GpuBackend::Auto,
            GpuBackend::Primary,
            GpuBackend::Dx12,
            GpuBackend::Vulkan,
            GpuBackend::Gl,
            GpuBackend::All,
        ] {
            assert_eq!(GpuBackend::parse(backend.as_str()), Ok(backend));
        }
    }

    #[test]
    fn android_auto_prefers_vulkan_then_gles() {
        let ladder = GpuBackend::android_auto_ladder();
        assert_eq!(ladder[0], ("vulkan", wgpu::Backends::VULKAN));
        assert_eq!(ladder[1], ("gles", wgpu::Backends::GL));
    }

    #[test]
    fn explicit_backend_yields_a_single_step_ladder() {
        assert_eq!(GpuBackend::Vulkan.ladder().len(), 1);
        assert_eq!(GpuBackend::Vulkan.ladder()[0].1, wgpu::Backends::VULKAN);
        assert_eq!(GpuBackend::Gl.ladder()[0].1, wgpu::Backends::GL);
        assert!(
            GpuBackend::Auto.backends().is_none(),
            "Auto lets the platform pick the order"
        );
        assert!(!GpuBackend::Auto.ladder().is_empty());
    }
}
