use yu_format::Codec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogPlan {
    pub button: u8,
    pub text: Option<Vec<u8>>,
}

pub fn cancel_button(default_button: u8, button_count: u8) -> u8 {
    let count = button_count.max(1);
    if count >= 2 {
        count
    } else {
        default_button.max(1).min(count)
    }
}

pub fn non_input_answer(button_count: u8, default_button: u8) -> u8 {
    default_button.max(1).min(button_count.max(1))
}

pub fn build_answer(input: bool, button_count: u8, default_button: u8, text: Option<&str>, codec: Codec) -> DialogPlan {
    if !input {
        return DialogPlan {
            button: non_input_answer(button_count, default_button),
            text: None,
        };
    }
    match text {
        Some(value) => DialogPlan {
            button: 1,
            text: Some(
                codec
                    .encode(value, b"dialog-answer")
                    .unwrap_or_else(|_| codec.encode_lossy(value)),
            ),
        },
        None => DialogPlan {
            button: cancel_button(default_button, button_count),
            text: Some(Vec::new()),
        },
    }
}

pub fn truncate_to_char_limit(input: &str, limit_chars: u32) -> String {
    if limit_chars == 0 {
        return input.to_string();
    }
    input.chars().take(limit_chars as usize).collect()
}

pub fn swkbd_max_chars(input_limit: u32) -> u32 {
    const DEFAULT_MAX_CHARS: u32 = 64;
    if input_limit == 0 {
        DEFAULT_MAX_CHARS
    } else {
        input_limit.min(500)
    }
}

pub trait KeyboardProvider {
    fn prompt_text(&mut self, header: &str, guide: &str, initial: &str, max_chars: u32) -> Option<String>;
}

pub struct SwitchKeyboard;

impl KeyboardProvider for SwitchKeyboard {
    fn prompt_text(&mut self, header: &str, guide: &str, initial: &str, max_chars: u32) -> Option<String> {
        #[cfg(target_os = "horizon")]
        {
            crate::horizon::swkbd::show_text_keyboard(header, guide, initial, max_chars)
        }
        #[cfg(not(target_os = "horizon"))]
        {
            let _ = (header, guide, initial, max_chars);
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingDialogView<'a> {
    pub caption: &'a [u8],
    pub text: &'a [u8],
    pub default_input: &'a [u8],
    pub buttons_count: u8,
    pub default_button: u8,
    pub input: bool,
    pub input_limit: u32,
    pub codec: Codec,
}

pub fn decide_dialog_answer(
    req: PendingDialogView<'_>,
    tunnel: Option<&yu_format::text::TunnelTable>,
    keyboard: &mut dyn KeyboardProvider,
) -> (u8, Option<Vec<u8>>) {
    if !req.input {
        let button = non_input_answer(req.buttons_count, req.default_button);
        return (button, None);
    }
    let initial = yu_host::dialog::decode_dialog_text(req.codec, tunnel, req.default_input, b"dialog-input");
    let header = yu_host::dialog::decode_dialog_text(req.codec, tunnel, req.caption, b"dialog-caption");
    let body = yu_host::dialog::decode_dialog_text(req.codec, tunnel, req.text, b"dialog-text");
    let guide = if header.is_empty() {
        body
    } else if body.is_empty() || body == header {
        header.clone()
    } else {
        format!("{header}\n{body}")
    };
    let typed = keyboard.prompt_text(&header, &guide, &initial, swkbd_max_chars(req.input_limit));
    match typed {
        Some(value) => {
            let clipped = truncate_to_char_limit(&value, req.input_limit);
            let plan = build_answer(true, req.buttons_count, req.default_button, Some(&clipped), req.codec);
            (plan.button, plan.text)
        }
        None => (
            cancel_button(req.default_button, req.buttons_count),
            Some(req.default_input.to_vec()),
        ),
    }
}

pub fn handle_engine_dialogs_with(engine: &mut yu_engine::engine::Engine, keyboard: &mut dyn KeyboardProvider) {
    if engine.pending_dialogs().is_empty() {
        return;
    }
    for _ in 0..16 {
        let Some(request) = engine.pending_dialogs().first().cloned() else {
            break;
        };
        let tunnel = engine.text_tunnel();
        let view = PendingDialogView {
            caption: &request.caption,
            text: &request.text,
            default_input: &request.default_input,
            buttons_count: request.buttons.count(),
            default_button: request.default_button,
            input: request.input,
            input_limit: request.input_limit,
            codec: request.codec,
        };
        let (button, text) = decide_dialog_answer(view, tunnel.as_ref(), keyboard);
        if let Err(error) = engine.answer_dialog(request.id, button, text.as_deref()) {
            log::warn!("answer_dialog({}) failed: {error}", request.id);
            break;
        }
        if request.input {
            break;
        }
    }
}
