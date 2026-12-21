use std::fs;
use std::path::Path;
use std::path::PathBuf;

pub const GAME_TITLE: &str = "Euphoria HD";
pub const SUPPORT_DIR_NAME: &str = "Euphoria HD";

#[derive(Debug, Clone)]
pub struct HostDirs {
    pub support_dir: PathBuf,
    pub save_dir: PathBuf,
    pub data_root: PathBuf,
    pub patch_root: Option<PathBuf>,
    pub font_roots: Vec<PathBuf>,
    pub true_names: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    pub data_dir: Option<PathBuf>,
    pub save_dir: Option<PathBuf>,
    pub resources_dir: Option<PathBuf>,
    pub true_names: bool,
}

pub fn application_support_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EUPHORIA_MACOS_SUPPORT_DIR").filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Library").join("Application Support").join(SUPPORT_DIR_NAME)
}

pub fn bundle_resources_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let parent = exe.parent()?;
    if parent.file_name().is_some_and(|name| name == "MacOS") {
        let resources = parent.join("../Resources");
        return resources.is_dir().then_some(resources);
    }
    None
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
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "ypf"))
        })
    {
        return true;
    }
    ["ysbin", "cg", "cgsys", "se", "bgm", "voice", "config"]
        .iter()
        .any(|name| dir.join(name).is_dir())
}

pub fn normalize_game_dir(picked: &Path) -> PathBuf {
    if is_game_data_dir(picked) {
        return picked.to_path_buf();
    }
    let sub_game = picked.join("game");
    if is_game_data_dir(&sub_game) {
        return sub_game;
    }
    let sub_pac_parent = picked.join("pac");
    if sub_pac_parent.is_dir() {
        return picked.to_path_buf();
    }
    picked.to_path_buf()
}

impl HostDirs {
    pub fn resolve(options: &LaunchOptions) -> Result<Self, String> {
        let support_dir = application_support_dir();
        let resources_dir = options.resources_dir.clone().or_else(bundle_resources_dir);

        let mut font_roots = Vec::new();
        if let Some(res) = &resources_dir {
            font_roots.push(res.join("fonts"));
            font_roots.push(res.join("game"));
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(exe_dir) = exe.parent()
        {
            font_roots.push(exe_dir.join("fonts"));
        }
        font_roots.push(PathBuf::from("localization/fonts"));

        let mut data_candidates = Vec::new();
        if let Some(dir) = &options.data_dir {
            data_candidates.push(dir.clone());
        }
        if let Some(env_dir) = std::env::var_os("EUPHORIA_DATA_DIR").filter(|value| !value.is_empty()) {
            data_candidates.push(PathBuf::from(env_dir));
        }
        if let Some(res) = &resources_dir {
            data_candidates.push(res.join("game"));
        }
        data_candidates.push(support_dir.join("game"));
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            data_candidates.push(
                home.join("Library")
                    .join("Application Support")
                    .join("Euphoria")
                    .join("game"),
            );
        }
        data_candidates.push(
            support_dir
                .parent()
                .map(|p| p.join("Euphoria").join("game"))
                .unwrap_or_default(),
        );
        if let Ok(cwd) = std::env::current_dir() {
            data_candidates.push(cwd.join("game"));
        }

        let data_root = if let Some(explicit) = &options.data_dir {
            explicit.clone()
        } else {
            data_candidates
                .iter()
                .map(|dir| normalize_game_dir(dir))
                .find(|dir| is_game_data_dir(dir))
                .unwrap_or_else(|| PathBuf::from("game"))
        };

        let mut patch_candidates = Vec::new();
        if let Some(dir) = &options.resources_dir {
            patch_candidates.push(dir.clone());
            patch_candidates.push(dir.join("game"));
        }
        if let Some(res) = &resources_dir {
            patch_candidates.push(res.join("game"));
            patch_candidates.push(res.clone());
        }
        if let Some(env_patch) = std::env::var_os("EUPHORIA_PATCH_DIR").filter(|value| !value.is_empty()) {
            patch_candidates.push(PathBuf::from(env_patch));
        }
        let patch_root = patch_candidates.into_iter().find(|dir| {
            ["translate.json", "sjis_ext.bin"]
                .iter()
                .any(|name| dir.join(name).is_file())
                || dir.join("resources").is_dir()
                || dir.join("subtitles").is_dir()
        });

        Ok(Self {
            save_dir: options.save_dir.clone().unwrap_or_else(|| support_dir.join("save")),
            support_dir,
            data_root,
            patch_root,
            font_roots,
            true_names: options.true_names || truthy_env("EUPHORIA_TRUE_NAMES"),
        })
    }

    pub fn with_data_root(&self, data_root: PathBuf) -> Self {
        Self {
            data_root,
            support_dir: self.support_dir.clone(),
            save_dir: self.save_dir.clone(),
            patch_root: self.patch_root.clone(),
            font_roots: self.font_roots.clone(),
            true_names: self.true_names,
        }
    }

    pub fn fonts(&self) -> Vec<std::sync::Arc<Vec<u8>>> {
        const FONT_NAMES: [&str; 3] = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"];
        let mut fonts = Vec::new();
        for name in FONT_NAMES {
            let found = self
                .font_roots
                .iter()
                .map(|root| root.join(name))
                .find(|path| path.is_file())
                .and_then(|path| fs::read(path).ok());
            if let Some(bytes) = found {
                fonts.push(std::sync::Arc::new(bytes));
            }
        }
        fonts
    }
}

fn truthy_env(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loose_and_packed_data_dirs_are_recognized() {
        let base = std::env::temp_dir().join(format!("euphoria-macos-paths-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let packed = base.join("packed");
        fs::create_dir_all(packed.join("pac")).unwrap();
        fs::write(packed.join("pac/bn.ypf"), b"YPF\0").unwrap();
        assert!(is_game_data_dir(&packed));

        let loose = base.join("loose");
        fs::create_dir_all(loose.join("ysbin")).unwrap();
        assert!(is_game_data_dir(&loose));
        assert!(!is_game_data_dir(&base.join("missing")));

        fs::remove_dir_all(&base).unwrap();
    }
}
