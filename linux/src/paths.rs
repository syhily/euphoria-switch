use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

pub const GAME_TITLE: &str = "Euphoria HD";
pub const APP_DIR_NAME: &str = "euphoria";
pub const SUPPORT_DIR_ENV: &str = "EUPHORIA_LINUX_SUPPORT_DIR";
const SAVED_GAME_DIR_FILE: &str = "game_dir.txt";

#[derive(Debug, Clone)]
pub struct HostDirs {
    pub support_dir: PathBuf,
    pub save_dir: PathBuf,
    pub data_root: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    pub data_dir: Option<PathBuf>,
    pub save_dir: Option<PathBuf>,
    pub resources_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Run(LaunchOptions),

    Help,
}

pub fn parse_launch_args<I>(args: I) -> Result<CliAction, String>
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let mut launch = LaunchOptions::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let text = arg.to_str().ok_or_else(|| "non-UTF-8 argument".to_string())?;
        match text {
            "--data" => {
                launch.data_dir = Some(PathBuf::from(
                    iter.next()
                        .ok_or_else(|| "--data requires a directory path".to_string())?,
                ));
            }
            "--save" => {
                launch.save_dir = Some(PathBuf::from(
                    iter.next()
                        .ok_or_else(|| "--save requires a directory path".to_string())?,
                ));
            }
            "--resources" => {
                launch.resources_dir = Some(PathBuf::from(
                    iter.next()
                        .ok_or_else(|| "--resources requires a directory path".to_string())?,
                ));
            }
            "--help" | "-h" => return Ok(CliAction::Help),
            other => return Err(format!("unknown argument `{other}` (use --help)")),
        }
    }
    Ok(CliAction::Run(launch))
}

pub fn help_text() -> &'static str {
    "Euphoria_HD — native Linux host (winit Wayland/X11 + Vulkan + ALSA)\n\
     \n\
     Options:\n\
       --data <dir>       Game data directory (contains pac/*.ypf; never bundled)\n\
       --save <dir>       Save directory (default: $XDG_DATA_HOME/euphoria/save)\n\
       --resources <dir>  Optional resource directory containing game/\n\
       -h, --help         Print this help\n\
     \n\
     Environment:\n\
       EUPHORIA_DATA_DIR  Overrides the remembered game directory\n\
     \n\
     On first launch without game data, a folder picker prompts for the original\n\
     game folder (kdialog on KDE, zenity on GNOME/Ubuntu) and remembers the choice.\n\
     Required runtime services: Vulkan driver (Mesa/NVIDIA) and ALSA/PipeWire.\n"
}

pub fn is_absolute_or_non_empty(value: Option<&OsStr>) -> Option<PathBuf> {
    let os = value?;
    if os.is_empty() { None } else { Some(PathBuf::from(os)) }
}

pub fn xdg_data_home_from(home: Option<&Path>, xdg_data_home: Option<&OsStr>) -> PathBuf {
    if let Some(xdg) = xdg_data_home.map(PathBuf::from).filter(|p| p.is_absolute()) {
        return xdg;
    }
    home.map_or_else(|| PathBuf::from(".local/share"), |h| h.join(".local").join("share"))
}

pub fn support_dir_from(home: Option<&Path>, xdg_data_home: Option<&OsStr>, override_dir: Option<&OsStr>) -> PathBuf {
    if let Some(dir) = is_absolute_or_non_empty(override_dir) {
        return dir;
    }
    xdg_data_home_from(home, xdg_data_home).join(APP_DIR_NAME)
}

pub fn application_support_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    support_dir_from(
        home.as_deref(),
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        std::env::var_os(SUPPORT_DIR_ENV).as_deref(),
    )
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
    if picked.file_name().is_some_and(|name| name == "pac")
        && let Some(parent) = picked.parent()
        && is_game_data_dir(parent)
    {
        return parent.to_path_buf();
    }
    let sub_game = picked.join("game");
    if is_game_data_dir(&sub_game) {
        return sub_game;
    }
    picked.to_path_buf()
}

pub fn resolve_picked_game_dir(picked: &Path) -> Option<PathBuf> {
    let normalized = normalize_game_dir(picked);
    is_game_data_dir(&normalized).then_some(normalized)
}

pub fn saved_game_data_dir(support_dir: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(support_dir.join(SAVED_GAME_DIR_FILE)).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

pub fn remember_game_data_dir(support_dir: &Path, data_root: &Path) -> std::io::Result<()> {
    fs::create_dir_all(support_dir)?;
    fs::write(
        support_dir.join(SAVED_GAME_DIR_FILE),
        format!("{}\n", data_root.display()),
    )
}

pub fn data_candidates(
    options: &LaunchOptions,
    support_dir: &Path,
    resources_dir: Option<&Path>,
    env_data_dir: Option<&OsStr>,
    exe_dir: Option<&Path>,
    cwd: Option<&Path>,
    saved_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = &options.data_dir {
        out.push(dir.clone());
    }
    if let Some(env_dir) = is_absolute_or_non_empty(env_data_dir) {
        out.push(env_dir);
    }
    if let Some(res) = resources_dir {
        out.push(res.join("game"));
    }
    if let Some(exe_dir) = exe_dir {
        out.push(exe_dir.join("game"));
    }
    if let Some(saved) = saved_dir {
        out.push(saved.to_path_buf());
    }
    out.push(support_dir.join("game"));
    if let Some(cwd) = cwd {
        out.push(cwd.join("game"));
    }
    out
}

impl HostDirs {
    pub fn resolve(options: &LaunchOptions) -> Result<Self, String> {
        let support_dir = application_support_dir();
        let resources_dir = options.resources_dir.clone();
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        let cwd = std::env::current_dir().ok();
        let env_data_dir = std::env::var_os("EUPHORIA_DATA_DIR");
        let saved_dir = saved_game_data_dir(&support_dir);
        let candidates = data_candidates(
            options,
            &support_dir,
            resources_dir.as_deref(),
            env_data_dir.as_deref(),
            exe_dir.as_deref(),
            cwd.as_deref(),
            saved_dir.as_deref(),
        );

        let data_root = if let Some(explicit) = &options.data_dir {
            normalize_game_dir(explicit)
        } else {
            candidates
                .iter()
                .map(|dir| normalize_game_dir(dir))
                .find(|dir| is_game_data_dir(dir))
                .unwrap_or_else(|| support_dir.join("game"))
        };

        Ok(Self {
            save_dir: options.save_dir.clone().unwrap_or_else(|| support_dir.join("save")),
            support_dir,
            data_root,
        })
    }

    pub fn with_data_root(&self, data_root: PathBuf) -> Self {
        Self {
            data_root,
            support_dir: self.support_dir.clone(),
            save_dir: self.save_dir.clone(),
        }
    }
}

pub fn write_spv_cache(dir: &Path, files: &[(String, Vec<u8>)]) -> std::io::Result<PathBuf> {
    let spv_dir = dir.join("spv");
    fs::create_dir_all(&spv_dir)?;
    for (name, bytes) in files {
        let rel = Path::new(name);
        let Some(fname) = rel.file_name() else {
            continue;
        };
        if rel.components().count() != 1 {
            continue;
        }
        fs::write(spv_dir.join(fname), bytes)?;
    }
    Ok(spv_dir)
}
