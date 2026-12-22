mod decode;

use decode::decode_title;

pub const KERNEL_NAME: &str = "yuris-kernel";
pub const KERNEL_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub project_name: String,
    pub game_title: Option<String>,
    pub engine_version: u32,
    pub kernel_version: &'static str,
}

impl Identity {
    #[must_use]
    pub fn from_boot(project: &crate::project::Project, title_bytes: &[u8], engine_version: u32) -> Self {
        let project_name = project
            .root()
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned());
        let game_title = decode_title(title_bytes);
        Self {
            project_name,
            game_title,
            engine_version,
            kernel_version: KERNEL_VERSION,
        }
    }

    #[must_use]
    pub fn display_title(&self) -> &str {
        match &self.game_title {
            Some(title) if !title.is_empty() => title,
            _ => &self.project_name,
        }
    }

    #[must_use]
    pub fn engine_version_text(&self) -> String {
        format!("{}.{:03}", self.engine_version / 1000, self.engine_version % 1000)
    }

    #[must_use]
    pub fn window_title(&self) -> String {
        self.window_title_for(self.display_title())
    }

    #[must_use]
    pub fn window_title_for(&self, display: &str) -> String {
        format!(
            "{} · YU-RIS {} · {} {}",
            display,
            self.engine_version_text(),
            KERNEL_NAME,
            self.kernel_version
        )
    }

    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "game=\"{}\" yuris={} kernel={} {}",
            self.display_title(),
            self.engine_version_text(),
            KERNEL_NAME,
            self.kernel_version
        )
    }
}
