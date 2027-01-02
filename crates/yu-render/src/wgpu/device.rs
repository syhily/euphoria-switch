mod context;
mod flights;

pub use context::GpuContext;
pub use context::ProgramModules;
pub use context::suppress_precompiled_panic_hook_active;
pub use flights::QueueFlights;
use yu_diag::Boundary;
use yu_diag::Diag;

#[derive(Clone, Debug)]
pub struct DeviceOptions {
    pub backends: Option<wgpu::Backends>,
    pub power_preference: wgpu::PowerPreference,
    pub adapter_name: Option<String>,
    pub force_fallback_adapter: bool,
    pub limits: wgpu::Limits,
    pub instance: Option<wgpu::Instance>,
    pub error_file: Option<std::path::PathBuf>,
    pub dxc_compiler_path: Option<std::path::PathBuf>,
}

impl Default for DeviceOptions {
    fn default() -> Self {
        Self {
            backends: None,
            power_preference: wgpu::PowerPreference::HighPerformance,
            adapter_name: None,
            force_fallback_adapter: false,
            limits: wgpu::Limits::default(),
            instance: None,
            error_file: None,
            dxc_compiler_path: None,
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

impl std::fmt::Debug for GpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuContext")
            .field("adapter", &self.adapter_info.name)
            .field("backend", &self.backend)
            .field("text_storage", &self.text_storage)
            .finish()
    }
}

pub(crate) fn record_device_error(error_file: Option<&std::path::Path>, detail: &str) {
    if let Some(path) = error_file {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, detail);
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
        Diag::fatal(ADAPTER_UNAVAILABLE, Boundary::Platform).with_detail(format!(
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

pub const ADAPTER_UNAVAILABLE: &str = "platform.gpu.adapter_unavailable";
pub const DEVICE: &str = "platform.gpu.device";
pub const LIMIT: &str = "platform.gpu.limit";
pub const TARGET: &str = "platform.gpu.target";
pub const PIPELINE: &str = "platform.gpu.pipeline";
pub const BIND_GROUP: &str = "platform.gpu.bind_group";
pub const READBACK: &str = "platform.gpu.readback";
