use std::fs;

use yu_engine::engine::Engine;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

use crate::app::build_engine;
use crate::app::decompress_z;
use crate::paths::HostDirs;
use crate::present::DxPresenter;
use crate::window::WinWindow;

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

fn dxc_stamp() -> String {
    format!("dxc-1.8.2502-{}", std::env::consts::ARCH)
}

fn is_software_adapter(info: &wgpu::AdapterInfo) -> bool {
    if info.device_type == wgpu::DeviceType::Cpu {
        return true;
    }
    let n = info.name.to_ascii_lowercase();
    n.contains("warp")
        || n.contains("basic render")
        || n.contains("llvmpipe")
        || n.contains("swiftshader")
        || n.contains("software")
}

fn pick_dx12_adapter_names() -> (Vec<String>, Vec<String>) {
    let backends = wgpu::Backends::DX12;
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    let instance = wgpu::Instance::new(desc);
    let adapters = pollster::block_on(instance.enumerate_adapters(backends));
    let mut hardware = Vec::new();
    let mut software = Vec::new();
    for adapter in &adapters {
        let info = adapter.get_info();
        log::info!("D3D12 candidate adapter: {} type={:?}", info.name, info.device_type);
        if is_software_adapter(&info) {
            software.push(info.name);
        } else {
            hardware.push(info.name);
        }
    }
    (hardware, software)
}

static PRELOADED_DXC: std::sync::OnceLock<Result<std::path::PathBuf, String>> = std::sync::OnceLock::new();

pub(crate) fn dxc_path(dirs: &HostDirs) -> Result<std::path::PathBuf, String> {
    if DXCOMPILER_DLL_Z.is_empty() || DXIL_DLL_Z.is_empty() {
        return Err("bundled dxcompiler.dll not embedded".to_string());
    }
    if let Some(res) = PRELOADED_DXC.get() {
        return res.clone();
    }
    let res = (|| -> Result<std::path::PathBuf, String> {
        let dir = dirs.support_dir.join(format!("d3d-{}", std::env::consts::ARCH));
        fs::create_dir_all(&dir).map_err(|e| format!("create d3d cache dir failed: {e}"))?;
        let dxc_path = dir.join("dxcompiler.dll");
        let dxil_path = dir.join("dxil.dll");
        let stamp_path = dir.join(".stamp");
        let stamp = dxc_stamp();
        let stamp_ok = fs::read_to_string(&stamp_path).ok().as_deref() == Some(stamp.as_str())
            && dxc_path.is_file()
            && dxil_path.is_file();
        if !stamp_ok {
            let dxil_bytes = decompress_z(DXIL_DLL_Z)?;
            let dxc_bytes = decompress_z(DXCOMPILER_DLL_Z)?;
            fs::write(&dxil_path, &dxil_bytes).map_err(|e| format!("write dxil.dll failed: {e}"))?;
            fs::write(&dxc_path, &dxc_bytes).map_err(|e| format!("write dxcompiler.dll failed: {e}"))?;
            fs::write(&stamp_path, &stamp).map_err(|e| format!("write d3d stamp failed: {e}"))?;
        }
        preload_dll(&dxil_path)?;
        preload_dll(&dxc_path)?;
        Ok(dxc_path)
    })();
    let _ = PRELOADED_DXC.set(res.clone());
    res
}

fn preload_dll(path: &std::path::Path) -> Result<(), String> {
    #[cfg(not(windows))]
    let _ = path;
    #[cfg(windows)]
    // SAFETY: wide is a NUL-terminated UTF-16 path to a staged DLL kept alive for the synchronous LoadLibraryW call.
    unsafe {
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let h = windows_sys::Win32::System::LibraryLoader::LoadLibraryW(wide.as_ptr());
        if h.is_null() {
            let err = windows_sys::Win32::Foundation::GetLastError();
            return Err(format!(
                "LoadLibraryW failed for {} (win32 error {err})",
                path.display()
            ));
        }
    }
    Ok(())
}

fn create_gpu_context_with(dxc_path: Option<std::path::PathBuf>, adapter_name: &str) -> Result<GpuContext, String> {
    GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::DX12),
        adapter_name: Some(adapter_name.to_string()),
        dxc_compiler_path: dxc_path,
        ..DeviceOptions::default()
    })
    .map_err(|e| format!("D3D12 adapter={adapter_name}: {e}"))
}

pub(crate) fn create_cpu_composition_with_d3d12_present(
    dirs: &HostDirs,
    dxc_path: Option<std::path::PathBuf>,
    window: &WinWindow,
) -> Result<
    (
        GpuContext,
        Box<DxPresenter>,
        Engine,
        std::sync::Arc<yu_render::core::Surface>,
    ),
    String,
> {
    crate::seh_guard::run_guarded(|| -> Result<(GpuContext, Box<DxPresenter>, Engine, std::sync::Arc<yu_render::core::Surface>), String> {
        let mut ctx = create_dx12_gpu_context(dirs, dxc_path.clone())?;
        ctx.text_storage = false;
        ctx.error_file = Some(dirs.support_dir.join("gpu-error.txt"));
        let (raw_display, raw_window) = window.surface_handles();
        let presenter = DxPresenter::new(&ctx, raw_display, raw_window, window.client_size())?;
        let mut engine = build_engine(dirs, None)?;
        let first = engine.tick().map_err(|e| format!("initial CPU composition tick failed: {e}"))?;
        Ok((ctx, Box::new(presenter), engine, first.surface))
    })
}

pub(crate) fn create_dx12_gpu_context(
    _dirs: &HostDirs,
    dxc_path: Option<std::path::PathBuf>,
) -> Result<GpuContext, String> {
    let (hardware, software) = pick_dx12_adapter_names();
    let mut last_err = String::new();
    for adapter_name in hardware.iter().chain(software.iter()) {
        match create_gpu_context_with(dxc_path.clone(), adapter_name) {
            Ok(ctx) => {
                log::info!(
                    "using D3D12 adapter: {} ({:?})",
                    ctx.adapter_info.name,
                    ctx.adapter_info.device_type
                );
                return Ok(ctx);
            }
            Err(e) => {
                log::warn!("D3D12 adapter init failed: {e}");
                last_err = e;
            }
        }
    }
    if last_err.is_empty() {
        last_err = "no D3D12 adapter found".to_string();
    }
    Err(format!("D3D12 设备初始化失败：{last_err}"))
}
