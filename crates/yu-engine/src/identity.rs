mod icon;
pub use icon::IconImage;
use icon::load_icon;
use icon::read_i32;
use icon::read_u16;
use icon::read_u32;

mod decode;
use std::path::Path;
use std::path::PathBuf;

use decode::decode_dib_icon;
use decode::decode_title;
use yu_format::Codec as TextCodec;

use crate::project::Project;
use crate::project::json_escape;

pub const KERNEL_NAME: &str = "yuris-kernel";

pub const KERNEL_VERSION: &str = env!("CARGO_PKG_VERSION");

#[must_use]
pub fn supported_engine_version(version: u32) -> bool {
    version == 0 || version >= 255
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub project_name: String,

    pub game_title: Option<String>,

    pub engine_version: u32,

    pub kernel_version: &'static str,

    pub icon: Option<IconImage>,
}

impl Identity {
    #[must_use]
    pub fn from_boot(project: &Project, title_bytes: &[u8], engine_version: u32, with_icon: bool) -> Self {
        let project_name = project
            .root()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let game_title = decode_title(title_bytes);
        let icon = if with_icon { load_icon(project.root()) } else { None };
        Self {
            project_name,
            game_title,
            engine_version,
            kernel_version: KERNEL_VERSION,
            icon,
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
    pub fn engine_supported(&self) -> bool {
        supported_engine_version(self.engine_version)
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
        let icon = match &self.icon {
            Some(icon) => format!("{}x{}", icon.width, icon.height),
            None => "none".to_string(),
        };
        format!(
            "game=\"{}\" yuris={} kernel={} {} icon={icon}",
            self.display_title(),
            self.engine_version_text(),
            KERNEL_NAME,
            self.kernel_version
        )
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let icon = match &self.icon {
            Some(icon) => format!("\"icon\":\"{}x{}\"", icon.width, icon.height),
            None => "\"icon\":null".to_string(),
        };
        format!(
            "{{\"game\":{},\"project\":{},\"engine_version\":{},\
             \"engine_version_text\":\"{}\",\"kernel\":\"{}\",\
             \"kernel_version\":\"{}\",{icon}}}",
            match &self.game_title {
                Some(title) => format!("\"{}\"", json_escape(title)),
                None => "null".to_string(),
            },
            format!("\"{}\"", json_escape(&self.project_name)),
            self.engine_version,
            self.engine_version_text(),
            KERNEL_NAME,
            self.kernel_version,
        )
    }
}
