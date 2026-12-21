use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    pub data_dir: Option<PathBuf>,
    pub save_dir: Option<PathBuf>,
    pub true_names: bool,
}

#[derive(Debug, Clone)]
pub struct HostDirs {
    pub support_dir: PathBuf,
    pub patch_dir: PathBuf,
    pub save_dir: PathBuf,
    pub data_root: PathBuf,
    pub true_names: bool,
}

pub fn support_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EUPHORIA_SUPPORT_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    appdata.join("Euphoria")
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn is_game_data_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let pac = dir.join("pac");
    if pac.is_dir()
        && fs::read_dir(&pac).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|e| e.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ypf")))
        })
    {
        return true;
    }
    ["ysbin", "cg", "cgsys", "bn"].iter().any(|name| dir.join(name).is_dir())
}

fn ancestor_game_dirs(start: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for anc in start.ancestors().take(5) {
        out.push(anc.join("game"));
        out.push(anc.to_path_buf());
    }
    out
}

impl HostDirs {
    pub fn resolve(options: &LaunchOptions) -> Result<Self, String> {
        let support_dir = support_dir();
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dir) = &options.data_dir {
            candidates.push(dir.clone());
        }
        if let Some(env_dir) = std::env::var_os("EUPHORIA_DATA_DIR").filter(|v| !v.is_empty()) {
            candidates.push(PathBuf::from(env_dir));
        }
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        candidates.extend(ancestor_game_dirs(&exe_dir()));
        candidates.extend(ancestor_game_dirs(&cwd));
        candidates.push(cwd.join("game"));
        candidates.push(cwd.clone());
        candidates.push(support_dir.join("game"));

        let mut seen = Vec::new();
        candidates.retain(|c| {
            if seen.iter().any(|s: &PathBuf| s == c) {
                false
            } else {
                seen.push(c.clone());
                true
            }
        });

        let data_root = if let Some(explicit) = &options.data_dir {
            explicit.clone()
        } else {
            candidates
                .into_iter()
                .find(|dir| is_game_data_dir(dir))
                .unwrap_or_else(|| cwd.join("game"))
        };

        if !is_game_data_dir(&data_root) {
            return Err(format!(
                "找不到游戏数据目录（需要包含 pac/*.ypf）：{}\n\
                 请把 Euphoria HD.exe 放到游戏目录（含 pac 文件夹）内运行，或使用 --data <游戏目录> 指定。",
                data_root.display()
            ));
        }

        Ok(Self {
            patch_dir: support_dir.join("patch"),
            save_dir: options.save_dir.clone().unwrap_or_else(|| support_dir.join("save")),
            support_dir,
            data_root,
            true_names: options.true_names || truthy_env("EUPHORIA_TRUE_NAMES"),
        })
    }
}

fn truthy_env(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
}
