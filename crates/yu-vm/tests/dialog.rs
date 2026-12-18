use yu_test_support::evidence;
use yu_vm::dialog::*;
fn hex(text: &str) -> u32 {
    u32::from_str_radix(text.trim().trim_matches('"').trim_start_matches("0x"), 16).unwrap()
}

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

#[test]
fn dialog_underscore_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("p0_dialog_underscore_vectors.flat.tsv");
    let game = evidence!("p0_dialog_underscore_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p0_dialog_underscore_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "3");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.dialog"), get(&check, "handlers.10.game"));
    assert_eq!(
        get(&diff, "twins.underscore"),
        get(&check, "handlers.94.game")
    );
}

#[test]
fn messagebox_flags_and_let_values_match_0474() {
    use yu_test_support::evidence::get;
    let evidence = evidence!("p0_dialog_underscore_vectors.flat.tsv");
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
