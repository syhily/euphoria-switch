use yu_format::yscm::{Arg, Command, CommandTable};
use yu_test_support::evidence;
use yu_test_support::evidence::{get, int};
use yu_vm::tables::YscmTable;
use yu_vm::vm::handlers::*;

const COMMANDS: [&str; 21] = [
    "S_INT",
    "S_FLT",
    "S_STR",
    "END",
    "SAVEEND",
    "MOVIEEND",
    "SOUNDEND",
    "SOUNDINFO",
    "MOVIE",
    "YMV",
    "MENU",
    "MENUINFO",
    "LABELINFO",
    "CLIPACT",
    "TRAY",
    "FILEACT",
    "ERROR",
    "FLASH",
    "FLASHINFO",
    "FLASHEND",
    "YMVEND",
];

fn table_for(version: u32) -> Vec<HandlerKind> {
    let commands = (0..121u8)
        .map(|i| Command {
            name: COMMANDS
                .get(usize::from(i))
                .map_or_else(|| format!("X{i}"), <&str>::to_string)
                .into(),
            argc: 0,
            args: Vec::<Arg>::new(),
        })
        .collect();
    let yscm = YscmTable::from_format(CommandTable {
        version,
        commands,
        messages: vec![Vec::new(); 37],
        key_table: Box::new([0u8; 256]),
    })
    .expect("synthetic yscm");
    build_handler_table(
        &yscm,
        &yu_vm::semantics::SemanticProfile::from_yscm_version(version),
    )
}

#[test]
fn remaining_commands_match_on_both_builds() {
    let sdk = evidence!("p2_remaining_commands.flat.tsv");
    let game = evidence!("p2_remaining_commands_game.flat.tsv");
    let diff = evidence!("p2_remaining_commands_game_diff.flat.tsv");
    for (path, _) in &game {
        assert!(
            path.starts_with("PRODUCT.")
                || path.starts_with("SYSTEMINFO.")
                || sdk.iter().any(|(k, _)| k == path),
            "{path}: the game run adds PRODUCT only"
        );
    }
    let documented = [
        ("FILEACT.FILE+DELETE.external.site_offset", 1275, 1229),
        ("FILEACT.FILE+EXEC.external.site_offset", 1904, 1858),
        ("FILEACT.FILE+EXEC2.external.site_offset", 1588, 1542),
    ];
    for (path, value) in &sdk {
        if path.starts_with("PRODUCT.") || path.starts_with("SYSTEMINFO.") {
            continue;
        }
        let twin = get(&game, path);
        if let Some((_, s, g)) = documented.iter().find(|(p, _, _)| p == path) {
            assert_eq!(int(value), *s, "{path} (SDK)");
            assert_eq!(int(twin), *g, "{path} (game)");
            continue;
        }
        assert_eq!(twin, value, "{path}");
    }
    assert_eq!(get(&diff, "identical_cases"), "20");
    assert_eq!(get(&diff, "compared_cases"), "21");
    assert_eq!(get(&diff, "differing_leaves"), "3");
    assert_eq!(
        get(&diff, "PRODUCT.skipped"),
        "\"2014-only command (the game table's appended command 99)\""
    );
    assert_eq!(
        get(&diff, "SYSTEMINFO.skipped"),
        "\"2014-only command (the game table's appended command 77)\""
    );
    for case in ["NO+LET+SCRIPTNUM", "NO+LET+TEXTNUM", "LET+SCRIPTFILE"] {
        assert_eq!(
            get(&game, &format!("SYSTEMINFO.{case}.external.fault")),
            "\"read\"",
            "{case}"
        );
        assert_eq!(
            get(&game, &format!("SYSTEMINFO.{case}.ret")),
            "null",
            "{case}"
        );
    }
    for name in COMMANDS.iter().filter(|n| **n != "FILEACT") {
        assert_eq!(get(&diff, &format!("{name}.identical")), "true", "{name}");
    }
    assert_eq!(get(&diff, "FILEACT.identical"), "false");
    for (i, (path, s, g)) in documented.into_iter().enumerate() {
        assert_eq!(
            get(&diff, &format!("leaves.{i}.path")),
            &format!("\"{path}\"")
        );
        assert_eq!(int(get(&diff, &format!("leaves.{i}.sdk"))), s);
        assert_eq!(int(get(&diff, &format!("leaves.{i}.game"))), g);
    }
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for name in COMMANDS {
        let twin = get(&diff, &format!("twins.{}", name.to_lowercase()));
        assert!(
            check
                .iter()
                .any(|(k, v)| k.starts_with("handlers.") && k.ends_with(".game") && v == twin),
            "{name}: twin {twin} is a generator-verified game handler"
        );
    }
    assert_eq!(
        get(&diff, "twins.product"),
        get(&check, "game_extra_commands.99.game")
    );

    assert_eq!(get(&sdk, "FLASH.FILE+PLAY.ret"), "4294967295");
    assert_eq!(
        get(&sdk, "FLASH.FILE+PLAY.errors"),
        "[[\"0x45cb10\",104060]]"
    );
    assert_eq!(get(&sdk, "FLASH.FILE+PLAY.global_write_count"), "2");
    assert_eq!(get(&diff, "FLASH.identical"), "true");

    for name in ["S_INT", "S_FLT", "S_STR"] {
        let base = format!("{name}.0+0.");
        assert_eq!(get(&sdk, &format!("{base}ret")), "0", "{name} returns 0");
        assert_eq!(get(&sdk, &format!("{base}global_write_count")), "0");
        assert_eq!(get(&sdk, &format!("{base}external")), "null");
        assert_eq!(get(&sdk, &format!("{base}vars.0")), "-999");
    }
    for version in [495, 555] {
        let table = table_for(version);
        for name in ["S_INT", "S_FLT", "S_STR"] {
            let kind = table[COMMANDS.iter().position(|c| *c == name).unwrap()];
            assert!(
                matches!(kind, HandlerKind::Noop),
                "v{version}: {name} is the runtime no-op"
            );
        }
        for (i, name) in COMMANDS.iter().enumerate() {
            assert!(
                !matches!(table[i], HandlerKind::Unknown | HandlerKind::ScriptError),
                "v{version}: {name} has a handler"
            );
        }
    }
    assert_eq!(get(&sdk, "END.(none).global_write_count"), "1");
    assert_eq!(get(&sdk, "END.(none).global_writes.0.addr"), "\"0x7e05e8\"");
    assert_eq!(get(&sdk, "END.(none).global_writes.0.new"), "[1]");
    assert_eq!(get(&sdk, "END.RESTART.global_write_count"), "2");
    assert_eq!(
        get(&sdk, "END.RESTART.global_writes.0.addr"),
        "\"0x7e0284\""
    );
    assert_eq!(
        get(&sdk, "END.RESTART.global_writes.1.addr"),
        "\"0x7e05e8\""
    );
    assert_eq!(get(&sdk, "LABELINFO.#+LET+EXIST.vars.LET"), "1");
    assert_eq!(get(&sdk, "LABELINFO.#+LET.vars.LET"), "-999");
    assert_eq!(
        get(&sdk, "MOVIE.X+Y+SX+SY.global_write_count"),
        "4",
        "MOVIE[X,Y,SX,SY] stores the rectangle"
    );
    for (i, addr) in ["0x7e050c", "0x7e0510", "0x7e0514", "0x7e0518"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            get(&sdk, &format!("MOVIE.X+Y+SX+SY.global_writes.{i}.addr")),
            &format!("\"{addr}\"")
        );
    }
    assert_eq!(
        get(&sdk, "FILEACT.FILE+FILE2+COPY.external.import"),
        "\"kernel32.dll!CopyFileA\""
    );
    assert_eq!(
        get(&sdk, "FILEACT.FILE+DELETE.external.import"),
        "\"kernel32.dll!DeleteFileA\""
    );
    assert_eq!(
        get(&sdk, "FILEACT.FILE+EXEC.external.import"),
        "\"shell32.dll!ShellExecuteExA\""
    );
    assert_eq!(
        get(&sdk, "CLIPACT.TEXT+SET.external.import"),
        "\"kernel32.dll!GlobalAlloc\""
    );
}
