use std::cell::RefCell;
use std::rc::Rc;

use yu_format::script::ystb::Layout;
use yu_format::script::ystb::Segments;
use yu_gfx::GfxConfig;
use yu_gfx::GfxHost;
use yu_gfx::GfxState;
use yu_gfx::ParamTable;
use yu_gfx::Viewport;
use yu_model::input::InputTimeline;
use yu_model::tables::ScriptFile;
use yu_model::tables::YscmTable;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::BootConfig;
use yu_vm::Vm;

use crate::matrix::vm_text::int;
use crate::matrix::vm_text::literal;
use crate::matrix::vm_text::run;
use crate::matrix::vm_text::variable;

#[test]
#[ignore = "requires the local RomFS command and variable tables"]
fn vm_variable_text() {
    for unfused in [true, false] {
        run(unfused, false);
    }
}

#[test]
#[ignore = "requires local RomFS and a GPU adapter"]
fn vm_variable_text_gpu() {
    run(false, true);
}

fn cg_missing_asset_probe_script(table: &YscmTable, id: u32, sx: VarRef) -> ScriptFile {
    let mut code = Segments {
        version: table.version,
        layout: Layout::V5,
        count: 0,
        inst: vec![],
        args_index: vec![],
        args_data: vec![],
        line_numbers: vec![],
        tail_word: 0,
        trailing: vec![],
        code_offsets: vec![],
    };
    let mut emit = |name: &str, args: &[(&str, Vec<u8>)]| {
        let opcode = u8::try_from(table.index_of(name).unwrap()).unwrap();
        let params = &table.command(opcode).unwrap().params;
        code.inst.extend_from_slice(&[opcode, args.len() as u8, 0, 0]);
        for (i, (key, payload)) in args.iter().enumerate() {
            let slot = if name == "LET" {
                i
            } else {
                params
                    .iter()
                    .position(|p| p.name == *key)
                    .unwrap_or_else(|| panic!("missing {name}.{key}"))
            };
            code.args_index.extend_from_slice(&[slot as u8, 0, 0, 0]);
            code.args_index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            code.args_index
                .extend_from_slice(&(code.args_data.len() as u32).to_le_bytes());
            code.args_data.extend_from_slice(payload);
        }
        code.count += 1;
        code.line_numbers.extend_from_slice(&code.count.to_le_bytes());
    };
    emit(
        "CG",
        &[
            ("ID", literal("missing-probe")),
            ("Z", int(0)),
            ("FILE", literal("no/such/asset/probe")),
        ],
    );
    emit(
        "CGINFO",
        &[
            ("ID", literal("missing-probe")),
            ("SX", int(1)),
            ("LET", variable(sx, b'V')),
        ],
    );
    emit("RETURN", &[]);
    ScriptFile::parse(id, &code.encrypt(table.version, &[0; 4]), [0; 4]).unwrap()
}

fn run_cg_missing_asset_probe(unfused: bool) -> i64 {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/nsp/romfs/game");
    let project = yu_engine::project::Project::discover(&root, None).unwrap();
    let mut vm = Vm::boot_with_aux(
        project.open_source().unwrap(),
        Some(project.open_aux().unwrap()),
        BootConfig {
            record_events: false,
            script_key: project.resolve_script_key(None).unwrap().bytes,
            ..Default::default()
        },
    )
    .unwrap();
    vm.set_unfused(unfused);
    let sx = VarRef::new(VarSpace::At, 60002);
    vm.store_mut().declare(sx, ElemType::Int, &[], &Value::Int(-1));
    let id = vm.tables().boot.scripts.len() as u32;
    let table = &vm.tables().boot.yscm;
    let gfx = GfxState::new(ParamTable::new(table.clone()), GfxConfig::new(Viewport::new(4, 1)));
    let gfx = Rc::new(RefCell::new(gfx));
    let file = cg_missing_asset_probe_script(table, id, sx);
    let scripts = &mut vm.tables_mut().scripts;
    scripts.resize_with(id as usize + 1, || None);
    scripts[id as usize] = Some(Box::new(file));
    vm.set_graphics_host(Box::new(GfxHost::new(gfx)));
    assert!(vm.debug_jump_task(yu_vm::task::MAIN_TASK_ID, id, 0).unwrap());
    let report = vm.tick_at(16, &InputTimeline::new());
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    vm.store().read(sx, &[]).unwrap().as_int().unwrap()
}

#[test]
#[ignore = "requires the local RomFS command and variable tables"]
fn vm_compiled_cg_records_missing_asset_size() {
    assert_eq!(run_cg_missing_asset_probe(true), 1);
    assert_eq!(run_cg_missing_asset_probe(false), 1);
}
