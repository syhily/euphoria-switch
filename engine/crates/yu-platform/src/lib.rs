//! `yu-platform` · 平台装配层:每个平台性子域一个模块。
//!
//! - [`horizon`]:libnx 侧服务(随机数后端注册、SaveData commit);
//! - [`disk`]:宿主磁盘剩余空间查询(`v555 PRODUCT[COM=34]` 的数据源);
//! - [`input`]:宿主平台输入翻译(物理键码 → 引擎按钮、光标策略);
//! - [`movie`]:`MOVIE` 的内嵌纯软件 MPEG-1 解码(pl_mpeg 移植)。
//!
//! 各模块按目标平台 `cfg` 门控;不承载内核执行语义(那属于 `yu-rt`)。

pub mod disk;
pub mod horizon;
pub mod input;
pub mod movie;
