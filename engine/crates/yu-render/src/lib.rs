//! `yu-render` · 渲染域:两个后端共享的契约与平台设施 + 两条独立后端实现。
//!
//! - [`core`]:`Surface`、`RenderReport`、`SkippedOp`、`TextureStore`(资产解码)、
//!   `TextComposer`(字形栅格化)、图像加工缓存键、共享区域重采样、确定性 PNG 编码。
//!   这里**不放**任何后端行为:软后端的 `apply_*` 像素算法、wgpu 后端的
//!   管线/目标管理各自留在 [`soft`]/[`wgpu`](`docs/architecture/backends.md`)。
//! - [`soft`](`backend-soft` feature):CPU 模式 + 对拍基线,确定性参考实现。
//! - [`wgpu`](`backend-wgpu` feature):GPU 模式;Switch 上由 deko3d 承载。

pub mod core;

/// 确定性软件参考后端(CPU 模式)。
#[cfg(feature = "backend-soft")]
pub mod soft;

/// wgpu GPU 后端。
#[cfg(feature = "backend-wgpu")]
pub mod wgpu;
