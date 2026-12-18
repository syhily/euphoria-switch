mod gpu_context;
pub use gpu_context::GpuContext;

use yu_diag::{Boundary, Diag};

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

    pub fn android_auto_ladder() -> Vec<(&'static str, wgpu::Backends)> {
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

impl std::fmt::Debug for GpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuContext")
            .field("adapter", &self.adapter_info.name)
            .field("backend", &self.backend)
            .field("text_storage", &self.text_storage)
            .finish()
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
