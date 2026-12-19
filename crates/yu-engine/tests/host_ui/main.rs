use yu_engine::host_ui::*;
use yu_vm::dialog::DialogButtons;
use yu_vm::dialog::DialogIcon;
use yu_vm::dialog::DialogRequest;

mod host_dialog_maps_display_text_tests;
fn cp932(text: &str) -> Vec<u8> {
    yu_format::Codec::Cp932
        .encode(text, &[])
        .expect("the test text must be encodable")
}

fn input_request() -> DialogRequest {
    DialogRequest {
        id: 7,
        task: "es_Scenario".to_string(),
        caption: cp932("名前"),
        text: cp932("名前を入力してください"),
        buttons: DialogButtons::Ok,
        default_button: 1,
        icon: DialogIcon::None,
        input: true,
        input_limit: 0,
        default_input: cp932("彼女のクラブはあのクラブ"),
        let_target: None,
        letstr_target: None,
        ignored_params: Vec::new(),
        codec: yu_format::Codec::Cp932,
    }
}

fn yes_no_request() -> DialogRequest {
    DialogRequest {
        id: 8,
        task: "es.IDSubTask".to_string(),
        caption: cp932("確認"),
        text: cp932("終了しますか?"),
        buttons: DialogButtons::YesNo,
        default_button: 1,
        icon: DialogIcon::Question,
        input: false,
        input_limit: 0,
        default_input: Vec::new(),
        let_target: None,
        letstr_target: None,
        ignored_params: Vec::new(),
        codec: yu_format::Codec::Cp932,
    }
}
