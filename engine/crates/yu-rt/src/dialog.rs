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

    pub fn encode_input_with(codec: yu_format::Codec, text: &str) -> Result<Vec<u8>, yu_log::Diag> {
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
            DialogError::UnknownId(id) => {
                write!(f, "DIALOG#{id} does not exist or is already answered")
            }
            DialogError::InvalidButton { id, button, count } => {
                write!(
                    f,
                    "DIALOG#{id} button ordinal {button} out of range (valid 1..={count})"
                )
            }
            DialogError::MissingText { id } => {
                write!(f, "DIALOG#{id} is a text input; the answer must carry text")
            }
        }
    }
}

impl std::error::Error for DialogError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> u32 {
        u32::from_str_radix(text.trim().trim_matches('"').trim_start_matches("0x"), 16).unwrap()
    }

    /// The Win32 `MessageBox` flags the 0.474 `DIALOG` handler (`0x45c1cb` path) builds from the
    /// port's own enums: button set (`MB_OK` / `MB_OKCANCEL` / `MB_YESNOCANCEL` / `MB_YESNO`),
    /// default button (`MB_DEFBUTTON2/3`; 1 and 4 add nothing) and icon slot (1 asterisk, 2
    /// question, 3 warning, 4 hand, otherwise none).
    fn win32_utype(buttons: DialogButtons, default_button: u8, icon: DialogIcon) -> u32 {
        let set = match buttons {
            DialogButtons::Ok => 0x0,
            DialogButtons::OkCancel => 0x1,
            DialogButtons::YesNoCancel => 0x3,
            DialogButtons::YesNo => 0x4,
        };
        let def = match default_button {
            2 => 0x100,
            3 => 0x200,
            _ => 0x0,
        };
        let icon = match icon {
            DialogIcon::Information => 0x40,
            DialogIcon::Question => 0x20,
            DialogIcon::Warning => 0x30,
            DialogIcon::Error => 0x10,
            DialogIcon::None => 0x0,
        };
        set | def | icon
    }

    /// `p0_dialog_underscore_vectors_game.json` against the SDK run: DIALOG's `MessageBoxA`
    /// ordinals, the input dialog parameters and `_`'s formatted append are identical on the game
    /// build (handlers 0x438b9c -> 0x438ad0, 0x44e138 -> 0x44f45c; the dialog procedure pointer
    /// and the error reporters are recorded under their 0.474 labels on both builds).
    #[test]
    fn dialog_underscore_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p0_dialog_underscore_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p0_dialog_underscore_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p0_dialog_underscore_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "3");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&diff, "twins.dialog"), get(&check, "handlers.10.game"));
        assert_eq!(
            get(&diff, "twins.underscore"),
            get(&check, "handlers.94.game")
        );
    }

    /// `reverse/evidence/p0_dialog_underscore_vectors.json` `dialog_messagebox` (real handler
    /// against a stubbed `MessageBoxA`): the button mode selects the `uType`, a Win32 return
    /// maps to the 1-based button for the `LET` target (6 → Yes = 1, 7 → No = 2, Cancel = 3) and
    /// an impossible return yields −99; DEFBUTTON 1..4 and ICON 1..5 add the recorded flags;
    /// `YESNOCANCEL` outranks `YESNO` when both are given, and a `LET FLT` receives `2.0` for
    /// "No".
    #[test]
    fn messagebox_flags_and_let_values_match_0474() {
        use crate::test_evidence::{get, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_dialog_underscore_vectors.flat.tsv"
        ));
        let buttons_of = |mode: &str| match mode {
            "OK_default" | "OK_kw" => DialogButtons::Ok,
            "OKCANCEL" => DialogButtons::OkCancel,
            "YESNO" => DialogButtons::YesNo,
            "YESNOCANCEL" => DialogButtons::YesNoCancel,
            other => panic!("{other}"),
        };
        let count = (0..)
            .take_while(|i| {
                evidence
                    .iter()
                    .any(|(p, _)| p == &format!("dialog_messagebox.matrix.{i}.mode"))
            })
            .count();
        assert_eq!(count, 14);
        for i in 0..count {
            let base = format!("dialog_messagebox.matrix.{i}");
            let mode = get(&evidence, &format!("{base}.mode")).trim_matches('"');
            let buttons = buttons_of(mode);
            let expected = hex(get(&evidence, &format!("{base}.uType_hex")));
            assert_eq!(
                win32_utype(buttons, 1, DialogIcon::None),
                expected,
                "{mode}"
            );
            let ret = get(&evidence, &format!("{base}.win32_ret"))
                .parse::<i64>()
                .unwrap();
            let let_int = get(&evidence, &format!("{base}.let_int"))
                .parse::<i64>()
                .unwrap();
            // The handler maps the Win32 return by button family: IDOK/IDCANCEL for OK and
            // OKCANCEL, IDYES/IDNO/IDCANCEL for YESNO and YESNOCANCEL; anything else is -99.
            let mapped = match buttons {
                DialogButtons::Ok | DialogButtons::OkCancel => match ret {
                    1 => Some(1),
                    2 => Some(2),
                    _ => None,
                },
                DialogButtons::YesNo | DialogButtons::YesNoCancel => match ret {
                    6 => Some(1),
                    7 => Some(2),
                    2 => Some(3),
                    _ => None,
                },
            };
            assert_eq!(
                mapped.map(i64::from).unwrap_or(-99),
                let_int,
                "{mode} ret {ret}"
            );
        }
        for (slot, flag) in [("1", "0x0"), ("2", "0x100"), ("3", "0x200"), ("4", "0x0")] {
            assert_eq!(
                win32_utype(DialogButtons::Ok, slot.parse().unwrap(), DialogIcon::None),
                hex(flag),
                "DEFBUTTON {slot}"
            );
        }
        let icon_of = |slot: i64| DialogIcon::from_slot(slot);
        for (slot, flag) in [
            ("1", "0x40"),
            ("2", "0x20"),
            ("3", "0x30"),
            ("4", "0x10"),
            ("5", "0x0"),
        ] {
            assert_eq!(
                win32_utype(DialogButtons::Ok, 1, icon_of(slot.parse().unwrap())),
                hex(flag),
                "ICON {slot}"
            );
        }
        // Keyword precedence: every mode given -> YESNOCANCEL; OKCANCEL + YESNO -> YESNO.
        assert_eq!(
            win32_utype(DialogButtons::YesNoCancel, 1, DialogIcon::None),
            hex(get(&evidence, "dialog_messagebox.precedence_all"))
        );
        assert_eq!(
            win32_utype(DialogButtons::YesNo, 1, DialogIcon::None),
            hex(get(&evidence, "dialog_messagebox.precedence_okc_yn"))
        );
        let flt: f64 = get(&evidence, "dialog_messagebox.let_flt_yesno_no")
            .parse()
            .unwrap();
        assert_eq!(flt, 2.0, "LET FLT receives the button number as a double");
        assert_eq!(
            get(&evidence, "dialog_messagebox.let_str_error").trim(),
            "[\"0x45cb70\",\"0x18b14\"]",
            "LETSTR into a non-string target raises 0x18b14"
        );
        assert_eq!(
            get(&evidence, "dialog_input.ok_call.template").trim_matches('"'),
            "IDD_YSI"
        );
        assert_eq!(get(&evidence, "dialog_input.ok_call.inputlimit"), "32");
        assert_eq!(get(&evidence, "dialog_input.let_on_ok"), "1");
    }
}
