mod modal;
mod paint;
mod picker;

use modal::run_model_dialog;
pub use paint::dialog_height;
pub use paint::render_dialog_rgba;
pub use picker::parse_picked_stdout;
pub use picker::pick_game_folder_dialog;
pub use picker::picker_commands;
pub use picker::run_picker_commands;
use winit::event_loop::EventLoop;
use winit::window::Window;
use yu_engine::engine::Engine;
use yu_format::text::TunnelTable;
use yu_render::wgpu::GpuContext;
use yu_vm::dialog::DialogRequest;

use crate::dialog::DialogModel;
use crate::dialog::DialogOutcome;
use crate::ui_draw::FontBook;
use crate::ui_draw::approx_advance;

const DIALOG_W: u32 = 560;
const MARGIN: u32 = 20;
const BUTTON_H: u32 = 36;
const TITLE_H: u32 = 48;
const LINE_H: u32 = 26;
const BODY_PX: u16 = 18;
const INPUT_BOX_H: u32 = 38;

pub fn run_modal_dialog(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    parent: Option<&Window>,
    request: &DialogRequest,
    tunnel: Option<&TunnelTable>,
    fonts: &mut FontBook,
) -> DialogOutcome {
    let model = DialogModel::from_request(request, tunnel, DIALOG_W - MARGIN * 2, &|ch| {
        approx_advance(ch, BODY_PX)
    });
    run_model_dialog(event_loop, ctx, parent, model, fonts)
}

pub struct SimpleDialogSpec<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub labels: Vec<String>,
    pub default_index: usize,
    pub cancel_index: usize,
    pub input_default: Option<String>,
}

pub fn run_simple_dialog(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    parent: Option<&Window>,
    spec: SimpleDialogSpec,
    fonts: &mut FontBook,
) -> DialogOutcome {
    let buttons: Vec<crate::dialog::DialogButton> = spec
        .labels
        .into_iter()
        .enumerate()
        .map(|(idx, label)| crate::dialog::DialogButton {
            ordinal: (idx + 1) as u8,
            label,
        })
        .collect();
    if buttons.is_empty() {
        return DialogOutcome { button: 1, text: None };
    }
    let last_idx = buttons.len().saturating_sub(1);
    let default_idx = spec.default_index.min(last_idx);
    let cancel_idx = spec.cancel_index.min(last_idx);
    let default_button = buttons[default_idx].ordinal;
    let cancel_button = buttons[cancel_idx].ordinal;
    let input_enabled = spec.input_default.is_some();
    let input_text = spec.input_default.unwrap_or_default();
    let cursor = input_text.len();
    let body_text =
        crate::dialog::wrap_text(spec.body, DIALOG_W - MARGIN * 2, &|ch| approx_advance(ch, BODY_PX)).join("\n");
    let model = DialogModel {
        id: 0,
        caption: spec.title.to_string(),
        body_text,
        buttons,
        selected: default_idx,
        input_enabled,
        input_limit: 0,
        input_text,
        preedit: String::new(),
        cursor,
        default_button,
        cancel_button,
    };
    run_model_dialog(event_loop, ctx, parent, model, fonts)
}

pub fn answer_engine_dialogs(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    window: &Window,
    engine: &mut Engine,
    fonts: &mut FontBook,
) {
    while let Some(request) = engine.pending_dialogs().first().cloned() {
        let tunnel = engine.text_tunnel();
        let outcome = run_modal_dialog(event_loop, ctx, Some(window), &request, tunnel.as_ref(), fonts);
        let mut text_bytes = outcome
            .text
            .as_deref()
            .and_then(|t| yu_format::codec::encode(t, b"dialog-answer").ok());
        if request.requires_text() && text_bytes.is_none() {
            text_bytes = Some(Vec::new());
        }
        if let Err(error) = engine.answer_dialog(request.id, outcome.button, text_bytes.as_deref()) {
            log::warn!("answer_dialog failed: {error}");
            break;
        }
    }
}
