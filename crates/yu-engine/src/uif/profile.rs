use std::path::Path;
use std::path::PathBuf;

use yu_format::json;
use yu_format::json::Value;
use yu_format::text::TextTransform;
use yu_format::text::TunnelTable;

use crate::Failure;
use crate::patch::PatchFont;
use crate::project::Project;
use crate::uif::parse::parse_profile;
use crate::uif::parse_bson;
use crate::uif::strip_json_comments;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UifProfile {
    pub render: TextTransform,

    pub ui: TextTransform,

    pub font: Option<PatchFont>,

    pub window_title: Option<String>,

    pub tunnel: Option<TunnelTable>,

    pub conversion_codepage: u32,

    pub evidence: Vec<String>,
}

impl UifProfile {
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "render_rules={} ui_rules={} font={} title={} tunnel={} codepage={}",
            self.render.rules.len(),
            self.ui.rules.len(),
            self.font
                .as_ref()
                .map_or_else(|| "-".to_string(), |f| f.path.display().to_string()),
            self.window_title.as_deref().unwrap_or("-"),
            self.tunnel.is_some(),
            self.conversion_codepage
        )
    }

    #[must_use]
    pub fn apply_ui(&self, text: &str) -> String {
        if self.ui.is_empty() {
            text.to_string()
        } else {
            self.ui.apply(text)
        }
    }
}

pub fn detect(project: &Project) -> Result<Option<UifProfile>, Failure> {
    let root = project.root();
    let Some((path, value)) = load_config(root)? else {
        return Ok(None);
    };
    parse_profile(&path, root, &value)
}

pub(super) fn load_config(root: &Path) -> Result<Option<(PathBuf, Value)>, Failure> {
    let mut dir = Some(root);
    while let Some(current) = dir {
        let json_path = current.join("uif_config.json");
        if json_path.is_file() {
            let text = std::fs::read_to_string(&json_path)
                .map_err(|e| Failure::runtime(format!("failed to read {}: {e}", json_path.display())))?;

            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let text = strip_json_comments(text);
            let value =
                json::parse(&text).map_err(|e| Failure::runtime(format!("uif_config.json parse failed: {e}")))?;
            return Ok(Some((json_path, value)));
        }
        let dat_path = current.join("uif_config.dat");
        if dat_path.is_file() {
            let bytes = std::fs::read(&dat_path)
                .map_err(|e| Failure::runtime(format!("failed to read {}: {e}", dat_path.display())))?;
            let value =
                parse_bson(&bytes).map_err(|e| Failure::runtime(format!("uif_config.dat (BSON) parse failed: {e}")))?;
            return Ok(Some((dat_path, value)));
        }
        dir = current.parent();
    }
    Ok(None)
}
