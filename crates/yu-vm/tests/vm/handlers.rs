use yu_format::script::yscm::Arg;
use yu_format::script::yscm::Command;
use yu_format::script::yscm::CommandTable;
use yu_vm::tables::YscmTable;
use yu_vm::vm::handlers::*;

mod csv_parse_tests;
mod fileinfo_relation_tests;
mod if_break_tests;
mod image_extension_tests;
mod math3d_tests;
mod remaining_commands_tests;
mod system_screen_tests;
mod variables;
mod window_ops_tests;

fn synthetic(version: u32) -> YscmTable {
    let mut commands = Vec::with_capacity(121);
    for i in 0..121u8 {
        let name = match i {
            0 => "ALIAS".to_string(),
            7 => "CSV".to_string(),
            117 => "SYSTEMMODE".to_string(),
            _ => format!("X{i}"),
        };

        let args: Vec<Arg> = if i == 7 {
            vec![
                Arg {
                    name: "FILE".into(),
                    flag: 1,
                    kind: 0,
                },
                Arg {
                    name: "LET".into(),
                    flag: 0,
                    kind: 0,
                },
            ]
        } else {
            Vec::new()
        };
        commands.push(Command {
            name: name.into(),
            argc: args.len() as u8,
            args,
        });
    }
    YscmTable::from_format(CommandTable {
        version,
        commands,
        messages: vec![Vec::new(); 37],
        key_table: Box::new([0u8; 256]),
    })
    .expect("synthetic yscm")
}

#[test]
fn v555_routes_alias_and_csv_from_555_dispatch_table() {
    let t = build_handler_table(
        &synthetic(555),
        &yu_vm::semantics::SemanticProfile::from_yscm_version(555),
    );
    assert_eq!(t[0], HandlerKind::Noop, "v555 ALIAS = 0x423168 no-op");
    assert_eq!(t[7], HandlerKind::Csv, "v555 CSV = a real parser");
    assert_eq!(
        t[117],
        HandlerKind::ScriptError,
        "v555 SYSTEMMODE is still the default error slot"
    );
}

#[test]
fn legacy_routes_keep_0495_stub_semantics() {
    let t = build_handler_table(
        &synthetic(495),
        &yu_vm::semantics::SemanticProfile::from_yscm_version(495),
    );
    assert_eq!(t[0], HandlerKind::Unknown, "the 0.495 table has no ALIAS");
    assert_eq!(t[7], HandlerKind::NoopEval, "0.495 CSV is an empty stub");
}
