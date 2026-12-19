use yu_model::input::InputSettings;
use yu_model::input::InputState;
use yu_model::input::MouseSettingsPatch;
use yu_test_support::evidence;

#[test]
fn mouse_keyword_vectors_drive_apply_mouse() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let ev = evidence!("p2_mouse_vectors.flat.tsv");
    {
        let d = InputSettings::default();
        let row = |key: &str| get(&ev, &format!("initial_state.{key}"));
        assert_eq!(i64::from(d.mouse_mode), int(row("mode_596760")));
        assert_eq!(d.mouse_mode == 1, int(row("autohide_596764")) != 0);
        assert_eq!(d.mouse_time_ms as u32, int(row("time_596768")) as u32);
    }
    for label in ["cursor_hidden", "cursor_shown"] {
        let base = format!("keyword_groups.click_mode_time_wheel_{label}");
        let row = |key: &str| get(&ev, &format!("{base}.{key}"));
        assert_eq!(row("ret"), "0");
        assert_eq!(row("errors"), "[]");
        assert_eq!(row("counter_reads"), "[]");
        let mut st = InputState::new();
        st.settings_mut().mouse_mode = 1;
        st.apply_mouse(MouseSettingsPatch {
            mode: Some(1),
            time_ms: Some(2500),
            move_reactive: Some(0),
            click_reactive: Some(0),
            wheel_reactive: Some(0),
            cursor: None,
            x: None,
            y: None,
            hx: None,
            hy: None,
            id: None,
        });
        let s = st.settings();
        assert_eq!(i64::from(s.mouse_mode), int(row("mode_596760")));
        assert_eq!(s.mouse_mode == 1, int(row("autohide_596764")) != 0);
        assert_eq!(s.mouse_time_ms as u32, int(row("time_596768")) as u32);
        assert_eq!(s.move_reactive, int(row("win_move_2b6")) != 0, "{base}");
        assert_eq!(s.click_reactive, int(row("win_click_2b7")) != 0, "{base}");
        assert_eq!(s.wheel_reactive, int(row("win_wheel_2b8")) != 0, "{base}");
    }
    for (index, id, expected) in [
        (0i64, 0x7f00i64, 0i64),
        (1, 0x7f01, 1),
        (2, 0x7f02, 2),
        (3, 0x7f03, 3),
        (4, 0x7f04, 4),
        (5, 0x7f82, 5),
        (6, 0x7f83, 6),
        (7, 0x7f84, 7),
        (8, 0x7f85, 8),
        (9, 0x7f86, 9),
        (10, 0x7f88, 10),
        (11, 0x7f89, 11),
        (12, 0x7f8a, 12),
        (13, 0x7f8b, 13),
        (14, 0x7f00, 0),
        (-1, 0x7f00, 0),
    ] {
        let base = format!("keyword_groups.cursor_{index}");
        let calls = get(&ev, &format!("{base}.calls"));
        let needle = "\"LoadCursorA\",0,";
        let rest = &calls[calls.find(needle).expect("LoadCursorA") + needle.len()..];
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let loaded: i64 = rest[..end].parse().expect("cursor id");
        assert_eq!(loaded, id, "{base}");
        let mut st = InputState::new();
        st.apply_mouse(MouseSettingsPatch {
            mode: None,
            time_ms: None,
            move_reactive: None,
            click_reactive: None,
            wheel_reactive: None,
            cursor: Some(index),
            x: None,
            y: None,
            hx: None,
            hy: None,
            id: None,
        });
        assert_eq!(st.settings().cursor, expected, "{base}");
    }
    for value in [0i64, 1, 2, 3, -1, 0x1_0000_0000] {
        for state in ["cursor_hidden", "cursor_shown", "shown_awake", "hidden_awake"] {
            let base = format!("mode_time_flags.mode_{value}_{state}");
            let mut st = InputState::new();
            st.settings_mut().mouse_mode = 1;
            st.apply_mouse(MouseSettingsPatch {
                mode: Some(value),
                time_ms: None,
                move_reactive: None,
                click_reactive: None,
                wheel_reactive: None,
                cursor: None,
                x: None,
                y: None,
                hx: None,
                hy: None,
                id: None,
            });
            assert_eq!(
                i64::from(st.settings().mouse_mode),
                int(get(&ev, &format!("{base}.mode_596760"))),
                "{base}"
            );
            assert_eq!(
                st.settings().mouse_mode == 1,
                int(get(&ev, &format!("{base}.autohide_596764"))) != 0,
                "{base}"
            );
        }
    }
    for value in [2500i64, 0, -1, -2000, 0x1_0000_0005] {
        let base = format!("mode_time_flags.time_{value}");
        let recorded = int(get(&ev, &format!("{base}.time_596768")));
        let mut st = InputState::new();
        st.apply_mouse(MouseSettingsPatch {
            mode: None,
            time_ms: Some(value),
            move_reactive: None,
            click_reactive: None,
            wheel_reactive: None,
            cursor: None,
            x: None,
            y: None,
            hx: None,
            hy: None,
            id: None,
        });
        assert_eq!(st.settings().mouse_time_ms as u32, recorded as u32, "{base}");
        assert_eq!(st.settings().mouse_time_ms, i64::from(recorded as i32), "{base}");
    }
    for (name, field) in [
        ("move", "win_move_2b6"),
        ("click", "win_click_2b7"),
        ("wheel", "win_wheel_2b8"),
    ] {
        for value in [1i64, 0, 256, -1, 0x100] {
            let base = format!("mode_time_flags.{name}_{value}");
            let byte = int(get(&ev, &format!("{base}.{field}")));
            assert_eq!(byte, i64::from(value as u8), "{base} stored byte");
            let (m, c, w) = match name {
                "move" => (Some(value), None, None),
                "click" => (None, Some(value), None),
                _ => (None, None, Some(value)),
            };
            let mut st = InputState::new();
            st.apply_mouse(MouseSettingsPatch {
                mode: None,
                time_ms: None,
                move_reactive: m,
                click_reactive: c,
                wheel_reactive: w,
                cursor: None,
                x: None,
                y: None,
                hx: None,
                hy: None,
                id: None,
            });
            let s = st.settings();
            let flag = match name {
                "move" => s.move_reactive,
                "click" => s.click_reactive,
                _ => s.wheel_reactive,
            };
            assert_eq!(flag, byte != 0, "{base}");
        }
    }
    {
        let base = "warp.x_y";
        let mut st = InputState::new();
        st.apply_mouse(MouseSettingsPatch {
            mode: None,
            time_ms: None,
            move_reactive: None,
            click_reactive: None,
            wheel_reactive: None,
            cursor: None,
            x: Some(100),
            y: Some(200),
            hx: None,
            hy: None,
            id: None,
        });
        assert_eq!(
            st.cursor(),
            (
                int(get(&ev, &format!("{base}.win_x_2ac"))),
                int(get(&ev, &format!("{base}.win_y_2b0")))
            )
        );
        assert!(get(&ev, &format!("{base}.calls")).contains("[\"SetCursorPos\",110,400]"));
        assert_eq!(st.take_cursor_warp(), Some((Some(100), Some(200))));
        assert_eq!(st.take_cursor_warp(), None);
    }
    {
        let base = "warp.x_only_keeps_y";
        let mut st = InputState::new();
        st.set_cursor(7, 9);
        st.apply_mouse(MouseSettingsPatch {
            mode: None,
            time_ms: None,
            move_reactive: None,
            click_reactive: None,
            wheel_reactive: None,
            cursor: None,
            x: Some(100),
            y: None,
            hx: None,
            hy: None,
            id: None,
        });
        assert_eq!(
            st.cursor(),
            (
                int(get(&ev, &format!("{base}.win_x_2ac"))),
                int(get(&ev, &format!("{base}.win_y_2b0")))
            )
        );
        assert_eq!(st.take_cursor_warp(), Some((Some(100), None)));
    }
    for (case, hx, hy) in [
        ("id_with_asset_hx_8_hy_8", 8i64, 8i64),
        ("id_with_asset_hx_0x12345_hy_neg1", 0x12345, -1),
    ] {
        let base = format!("custom_cursor.{case}");
        let icon = ints(get(&ev, &format!("{base}.iconinfo")));
        let mut st = InputState::new();
        st.apply_mouse(MouseSettingsPatch {
            mode: None,
            time_ms: None,
            move_reactive: None,
            click_reactive: None,
            wheel_reactive: None,
            cursor: None,
            x: None,
            y: None,
            hx: Some(hx),
            hy: Some(hy),
            id: Some(b"ES.MCURSOR"),
        });
        assert_eq!(icon[0], 0, "{base} fIcon");
        assert_eq!(st.settings().cursor_hotspot, (icon[1], icon[2]), "{base}");
        assert_eq!(st.settings().cursor_id, b"ES.MCURSOR", "{base}");
    }
    {
        let base = "keyword_groups.hx_hy_id_without_asset_list";
        let mut st = InputState::new();
        st.apply_mouse(MouseSettingsPatch {
            mode: None,
            time_ms: None,
            move_reactive: None,
            click_reactive: None,
            wheel_reactive: None,
            cursor: None,
            x: None,
            y: None,
            hx: Some(8),
            hy: Some(8),
            id: Some(b"ES.MCURSOR"),
        });
        assert_eq!(get(&ev, &format!("{base}.ret")), "0");
        assert_eq!(get(&ev, &format!("{base}.calls")), "[]");
        assert_eq!(st.settings().cursor_hotspot, (8, 8));
        assert_eq!(st.settings().cursor_id, b"ES.MCURSOR");
    }
}
