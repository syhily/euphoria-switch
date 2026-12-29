#![allow(clippy::unwrap_used)]

use euphoria_linux::audio::LinuxAudio;
use euphoria_linux::dialog::DialogModel;
use euphoria_linux::dialog_ui::dialog_height;
use euphoria_linux::dialog_ui::render_dialog_rgba;
use euphoria_linux::ui_draw::FontBook;
use euphoria_linux::ui_draw::approx_advance;
use yu_engine::engine::AudioOut;
use yu_vm::dialog::DialogButtons;
use yu_vm::dialog::DialogIcon;
use yu_vm::dialog::DialogRequest;

const OPPOSANS_TTF: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../localization/fonts/OPPOSans.ttf"
));
const MISANS_TTF: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../localization/fonts/MiSans.ttf"));

fn sample_request(input: bool) -> DialogRequest {
    DialogRequest {
        id: 1,
        task: "t".to_string(),
        caption: b"Dialog".to_vec(),
        text: b"Hello world\nSecond line".to_vec(),
        buttons: DialogButtons::OkCancel,
        default_button: 1,
        icon: DialogIcon::None,
        input,
        input_limit: 64,
        default_input: b"abc".to_vec(),
        let_target: None,
        letstr_target: None,
        ignored_params: Vec::new(),
    }
}

#[test]
fn dialog_renderer_draws_text_input_and_buttons_headlessly() {
    let mut fonts = FontBook::new(OPPOSANS_TTF.to_vec(), MISANS_TTF.to_vec()).unwrap();

    assert!(fonts.glyph_nonzero_coverage('A', 18) > 20);
    assert!(fonts.measure_line("abcZ", 18) > fonts.measure_line("abc", 18) + 5);
    let mut model = DialogModel::from_request(&sample_request(true), None, 520, &|c| approx_advance(c, 18));
    let h = dialog_height(&model);
    let base = render_dialog_rgba(&model, &mut fonts, 560, h);
    assert_eq!(base.len(), (560 * h * 4) as usize);
    assert!(base.chunks_exact(4).any(|px| px[0] != 0x24));

    model.insert_text("Z");
    let with_text = render_dialog_rgba(&model, &mut fonts, 560, h);
    assert_ne!(base, with_text);

    model.selected = 1;
    let selected_second = render_dialog_rgba(&model, &mut fonts, 560, h);
    assert_ne!(with_text, selected_second);
}

#[test]
fn cjk_wrap_and_font_render_with_both_embedded_fonts() {
    let mut fonts = FontBook::new(OPPOSANS_TTF.to_vec(), MISANS_TTF.to_vec()).unwrap();
    let text = "日本語と简体中文のテキストを折り返して表示します。";
    let wrapped = euphoria_linux::dialog::wrap_text(text, 180, &|c| approx_advance(c, 18));
    assert!(wrapped.len() >= 3);
    let mut model = DialogModel::from_request(&sample_request(false), None, 520, &|c| approx_advance(c, 18));
    model.body_text = wrapped.join("\n");
    let h = dialog_height(&model);
    let rgba = render_dialog_rgba(&model, &mut fonts, 560, h);
    assert_eq!(rgba.len(), (560 * h * 4) as usize);
}

#[test]
fn audio_init_and_drop_never_hang_without_sound_device() {
    if let Ok(mut audio) = LinuxAudio::new() {
        audio.set_suspended(true);
        audio.set_suspended(false);
        drop(audio);
    }
}
