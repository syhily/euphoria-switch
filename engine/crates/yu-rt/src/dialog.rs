use crate::expr::LValue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogButtons {
    Ok,
    OkCancel,
    YesNo,
    YesNoCancel,
}

impl DialogButtons {
   
    pub const fn count(self) -> u8 {
        match self {
            DialogButtons::Ok => 1,
            DialogButtons::OkCancel | DialogButtons::YesNo => 2,
            DialogButtons::YesNoCancel => 3,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            DialogButtons::Ok => "ok",
            DialogButtons::OkCancel => "ok_cancel",
            DialogButtons::YesNo => "yes_no",
            DialogButtons::YesNoCancel => "yes_no_cancel",
        }
    }

   
    pub const fn label(self, index: u8) -> &'static str {
        match (self, index) {
            (DialogButtons::Ok, 1) => "ok",
            (DialogButtons::OkCancel, 1) => "ok",
            (DialogButtons::OkCancel, 2) => "cancel",
            (DialogButtons::YesNo, 1) => "yes",
            (DialogButtons::YesNo, 2) => "no",
            (DialogButtons::YesNoCancel, 1) => "yes",
            (DialogButtons::YesNoCancel, 2) => "no",
            (DialogButtons::YesNoCancel, 3) => "cancel",
            _ => "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogIcon {
    None,
    Information,
    Question,
    Warning,
    Error,
}

impl DialogIcon {
    pub(crate) fn from_slot(v: i64) -> Self {
        match v {
            1 => DialogIcon::Information,
            2 => DialogIcon::Question,
            3 => DialogIcon::Warning,
            4 => DialogIcon::Error,
            _ => DialogIcon::None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            DialogIcon::None => "none",
            DialogIcon::Information => "information",
            DialogIcon::Question => "question",
            DialogIcon::Warning => "warning",
            DialogIcon::Error => "error",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DialogRequest {
   
    pub id: u64,
   
    pub task: String,
   
    pub caption: Vec<u8>,
   
    pub text: Vec<u8>,
   
    pub buttons: DialogButtons,
   
    pub default_button: u8,
   
    pub icon: DialogIcon,
   
    pub input: bool,
   
    pub input_limit: u32,
   
    pub default_input: Vec<u8>,
   
    pub let_target: Option<LValue>,
   
    pub letstr_target: Option<LValue>,
   
   
   
   
   
   
   
    pub ignored_params: Vec<String>,
   
   
   
    pub codec: yu_format::Codec,
}

impl DialogRequest {
   
    pub fn accepts_button(&self, button: u8) -> bool {
        (1..=self.buttons.count()).contains(&button)
    }

   
    pub fn requires_text(&self) -> bool {
        self.input
    }

   
   
   
   
   
    pub fn caption_display(&self) -> String {
        decode_display(&self.caption, self.codec)
    }

   
    pub fn text_display(&self) -> String {
        decode_display(&self.text, self.codec)
    }

   
    pub fn default_input_display(&self) -> String {
        decode_display(&self.default_input, self.codec)
    }

   
   
   
   
   
    pub fn encode_input(text: &str) -> Result<Vec<u8>, yu_log::Diag> {
        Self::encode_input_with(yu_format::Codec::Cp932, text)
    }

   
    pub fn encode_input_with(
        codec: yu_format::Codec,
        text: &str,
    ) -> Result<Vec<u8>, yu_log::Diag> {
        codec.encode(text, &[])
    }
}

fn decode_display(bytes: &[u8], codec: yu_format::Codec) -> String {
    match codec.decode(bytes, bytes) {
        Ok(text) => text,
       
        Err(_) => codec.decode_lossy(bytes).0.into_iter().collect(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogError {
    UnknownId(u64),
    InvalidButton { id: u64, button: u8, count: u8 },
    MissingText { id: u64 },
}

impl std::fmt::Display for DialogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DialogError::UnknownId(id) => write!(f, "DIALOG#{id} does not exist or is already answered"),
            DialogError::InvalidButton { id, button, count } => {
                write!(f, "DIALOG#{id} button ordinal {button} out of range (valid 1..={count})")
            }
            DialogError::MissingText { id } => {
                write!(f, "DIALOG#{id} is a text input; the answer must carry text")
            }
        }
    }
}

impl std::error::Error for DialogError {}
