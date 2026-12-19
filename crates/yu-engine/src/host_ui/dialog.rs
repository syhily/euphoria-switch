use std::collections::BTreeMap;

use yu_format::json;
use yu_format::json::Value;
use yu_vm::dialog::DialogRequest;

use crate::engine::Engine;
use crate::host_ui::DialogButtons;
use crate::host_ui::DialogIcon;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostDialogSource {
    Script,
    Host,
}

impl HostDialogSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            HostDialogSource::Script => "script",
            HostDialogSource::Host => "host",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "script" => Some(HostDialogSource::Script),
            "host" => Some(HostDialogSource::Host),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostDialog {
    pub id: u64,

    pub source: HostDialogSource,

    pub task: String,

    pub caption: String,

    pub text: String,

    pub buttons: DialogButtons,

    pub default_button: u8,

    pub icon: DialogIcon,

    pub input: bool,

    pub input_limit: u32,

    pub default_input: String,
}

impl HostDialog {
    pub fn from_request(request: &DialogRequest) -> Self {
        Self {
            id: request.id,
            source: HostDialogSource::Script,
            task: request.task.clone(),
            caption: request.caption_display(),
            text: request.text_display(),
            buttons: request.buttons,
            default_button: request.default_button,
            icon: request.icon,
            input: request.input,
            input_limit: request.input_limit,
            default_input: request.default_input_display(),
        }
    }

    pub fn button_role(&self, index: u8) -> &'static str {
        self.buttons.label(index)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostDialogAnswer {
    pub id: u64,

    pub button: u8,

    pub input_text: Option<String>,
}

impl Engine {
    pub fn host_dialogs(&self) -> Vec<HostDialog> {
        self.pending_dialogs()
            .iter()
            .map(|request| {
                let mut dialog = HostDialog::from_request(request);
                if let Some(uif) = self.uif_profile() {
                    dialog.caption = uif.apply_ui(&dialog.caption);
                    dialog.text = uif.apply_ui(&dialog.text);
                    dialog.default_input = uif.apply_ui(&dialog.default_input);
                }
                dialog
            })
            .collect()
    }

    pub fn answer_host_dialog(&mut self, answer: &HostDialogAnswer) -> Result<(), yu_diag::Diag> {
        let codec = self
            .pending_dialogs()
            .iter()
            .find(|d| d.id == answer.id)
            .map_or(yu_format::Codec::Cp932, |d| d.codec);
        let text = match &answer.input_text {
            Some(input) => Some(DialogRequest::encode_input_with(codec, input)?),
            None => None,
        };
        self.answer_dialog(answer.id, answer.button, text.as_deref())
    }
}

pub fn dialogs_json(dialogs: &[HostDialog]) -> String {
    let mut entries = Vec::with_capacity(dialogs.len());
    for dialog in dialogs {
        let mut map = BTreeMap::new();
        map.insert("id".to_string(), Value::Number(dialog.id as f64));
        map.insert("source".to_string(), Value::String(dialog.source.as_str().to_string()));
        map.insert("task".to_string(), Value::String(dialog.task.clone()));
        map.insert("caption".to_string(), Value::String(dialog.caption.clone()));
        map.insert("text".to_string(), Value::String(dialog.text.clone()));
        let buttons = (1..=dialog.buttons.count())
            .map(|index| Value::String(dialog.button_role(index).to_string()))
            .collect();
        map.insert("buttons".to_string(), Value::Array(buttons));
        map.insert(
            "default_button".to_string(),
            Value::Number(f64::from(dialog.default_button)),
        );
        map.insert("icon".to_string(), Value::String(dialog.icon.as_str().to_string()));
        map.insert("input".to_string(), Value::Bool(dialog.input));
        map.insert("input_limit".to_string(), Value::Number(f64::from(dialog.input_limit)));
        map.insert("default_input".to_string(), Value::String(dialog.default_input.clone()));
        entries.push(Value::Object(map));
    }
    let mut root = BTreeMap::new();
    root.insert("protocol".to_string(), Value::Number(1.0));
    root.insert("dialogs".to_string(), Value::Array(entries));
    json::to_compact(&Value::Object(root))
}
