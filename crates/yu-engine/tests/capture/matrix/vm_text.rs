use super::*;
use std::rc::Rc;
use std::sync::Arc;
use yu_format::ystb::{Layout, Segments};
use yu_gfx::{GfxHost, GfxState, LayerCapture, TextureRef};
use yu_vfs::SharedMem;
use yu_vm::tables::ScriptFile;
use yu_vm::{BootConfig, ElemType, InputTimeline, VarRef, VarSpace, Vm};

fn literal(text: &str) -> Vec<u8> {
    let mut data = vec![b'M'];
    data.extend_from_slice(&u16::try_from(text.len() + 2).unwrap().to_le_bytes());
    data.extend_from_slice(format!("\"{text}\"").as_bytes());
    data
}

fn int(n: u8) -> Vec<u8> {
    vec![b'B', 1, 0, n]
}

fn variable(var: VarRef, op: u8) -> Vec<u8> {
    let [lo, hi] = var.id.to_le_bytes();
    vec![op, 3, 0, var.space.prefix(), lo, hi]
}

fn script(table: &YscmTable, id: u32, var: VarRef, target: VarRef) -> ScriptFile {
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
        code.inst
            .extend_from_slice(&[opcode, args.len() as u8, 0, 0]);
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
            code.args_index
                .extend_from_slice(&(payload.len() as u32).to_le_bytes());
            code.args_index
                .extend_from_slice(&(code.args_data.len() as u32).to_le_bytes());
            code.args_data.extend_from_slice(payload);
        }
        code.count += 1;
        code.line_numbers
            .extend_from_slice(&code.count.to_le_bytes());
    };
    let text_var = |op| variable(var, op);
    emit(
        "CG",
        &[
            ("ID", literal("page")),
            ("Z", int(0)),
            ("FILE", literal("")),
            ("SX", int(4)),
            ("SY", int(1)),
        ],
    );
    for (text, x, clear, saved, copy) in [
        ("ABC", 0, true, "long", "COPY"),
        ("D", 0, false, "short", "COPY2"),
        ("", 0, false, "empty", "COPY"),
        ("", 0, true, "blank", "COPY2"),
        ("E", 0, false, "first", "COPY"),
        ("F", 1, false, "final", "COPY2"),
    ] {
        emit("LET", &[("", text_var(b'V')), ("", literal(text))]);
        if clear {
            emit(
                "CGACT",
                &[
                    ("ID", literal("page")),
                    ("RECTPAINT3", int(1)),
                    ("SET", int(0)),
                ],
            );
        }
        emit(
            "CGACT",
            &[
                ("ID", literal("page")),
                ("TEXT", int(1)),
                ("SETSTR", text_var(b'H')),
                ("X", int(x)),
            ],
        );
        emit(
            "CGACT",
            &[
                ("ID", literal("page")),
                ("ID2", literal(saved)),
                (copy, int(1)),
            ],
        );
        emit("WAIT", &[("FRAME", int(1))]);
    }
    emit(
        "CGACT",
        &[
            ("ID", literal("page")),
            ("ID2", literal("peer")),
            ("COPY", int(1)),
        ],
    );
    let layer_var = |op| variable(target, op);
    for (layer, text, x, saved, copy, rebuild) in [
        ("peer", "X", 0, "left", "COPY2", false),
        ("page", "Y", 1, "right", "COPY", false),
        ("peer", "Z", 2, "rebuilt", "COPY2", true),
    ] {
        emit("LET", &[("", layer_var(b'V')), ("", literal(layer))]);
        emit("LET", &[("", text_var(b'V')), ("", literal(text))]);
        if rebuild {
            emit("CGEND", &[("ID", layer_var(b'H'))]);
            emit(
                "CGACT",
                &[
                    ("ID", literal("page")),
                    ("ID2", layer_var(b'H')),
                    ("COPY2", int(1)),
                ],
            );
        }
        emit(
            "CGACT",
            &[
                ("ID", layer_var(b'H')),
                ("TEXT", int(1)),
                ("SETSTR", text_var(b'H')),
                ("X", int(x)),
            ],
        );
        emit(
            "CGACT",
            &[
                ("ID", layer_var(b'H')),
                ("ID2", literal(saved)),
                (copy, int(1)),
            ],
        );
        emit("WAIT", &[("FRAME", int(1))]);
    }
    emit("RETURN", &[]);
    ScriptFile::parse(id, &code.encrypt(table.version, &[0; 4]), [0; 4]).unwrap()
}

fn run(unfused: bool, gpu: bool) {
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
    let var = VarRef::new(VarSpace::Dollar, 60000);
    let target = VarRef::new(VarSpace::Dollar, 60001);
    for slot in [var, target] {
        assert!(vm.store().slot(slot).is_none());
        vm.store_mut()
            .declare(slot, ElemType::Str, &[], &Value::Str(vec![]));
    }
    let id = vm.tables().boot.scripts.len() as u32;
    let table = &vm.tables().boot.yscm;
    let mut gfx = GfxState::new(
        ParamTable::new(table.clone()),
        GfxConfig::new(Viewport::new(4, 1)),
    );
    gfx.set_text_rasterizer(|draw| {
        let glyphs = draw
            .bytes
            .iter()
            .enumerate()
            .map(|(x, &byte)| yu_render::core::GlyphPlacement {
                x: draw.x as i32 + x as i32,
                y: draw.y as i32,
                blend: false,
                image: Arc::new(yu_font::GlyphImage {
                    width: 1,
                    height: 1,
                    left: 0,
                    top: 0,
                    advance: 256,
                    rgba: vec![byte, 85, 170, 255],
                }),
            })
            .collect();
        Some(yu_engine::engine::text_paint(glyphs))
    });
    let gfx = Rc::new(RefCell::new(gfx));
    let file = script(table, id, var, target);
    let scripts = &mut vm.tables_mut().scripts;
    scripts.resize_with(id as usize + 1, || None);
    scripts[id as usize] = Some(Box::new(file));
    vm.set_graphics_host(Box::new(GfxHost::new(gfx.clone())));
    assert!(vm
        .debug_jump_task(yu_vm::task::MAIN_TASK_ID, id, 0)
        .unwrap());
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    let mut runner = Runner::new(gpu);
    runner.reset_renderers();
    let pages = [
        ("ABC", "long", b"ABC\0"),
        ("D", "short", b"DBC\0"),
        ("", "empty", b"DBC\0"),
        ("", "blank", b"\0\0\0\0"),
        ("E", "first", b"E\0\0\0"),
        ("F", "final", b"EF\0\0"),
        ("X", "left", b"XF\0\0"),
        ("Y", "right", b"EY\0\0"),
        ("Z", "rebuilt", b"EYZ\0"),
    ];
    let cross_layer = [
        ("peer", b"EF\0\0", b"XF\0\0"),
        ("page", b"EY\0\0", b"XF\0\0"),
        ("peer", b"EY\0\0", b"EYZ\0"),
    ];
    let single_frames = pages.len() - cross_layer.len();
    for (n, (text, _, current)) in pages.iter().enumerate() {
        let report = vm.tick_at(n as u32 * 16, &InputTimeline::new());
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(
            vm.store().read(var, &[]).unwrap(),
            Value::Str(text.as_bytes().to_vec())
        );
        let state = gfx.borrow();
        check_state(&state).unwrap();
        let frame = state.frame();
        assert!(frame.text_draws.is_empty());
        let mut snapshots = Vec::new();
        let mut layers: Vec<_> = pages[..=n]
            .iter()
            .map(|(_, name, letters)| (*name, *letters))
            .collect();
        if n < single_frames {
            layers.push(("page", *current));
        } else {
            let (layer, page, peer) = cross_layer[n - single_frames];
            assert_eq!(
                vm.store().read(target, &[]).unwrap(),
                Value::Str(layer.as_bytes().to_vec())
            );
            layers.extend([("page", page), ("peer", peer)]);
        }
        for (name, letters) in layers {
            let expected = letters
                .map(|c| if c == 0 { [0; 4] } else { [c, 85, 170, 255] })
                .concat();
            let image = capture.capture(&state, name.as_bytes()).unwrap().unwrap();
            assert_eq!(image.rgba, expected, "{name} frame {n}");
            let key = yu_gfx::path::normalize(name.as_bytes(), None, false).path;
            let TextureRef::Snapshot(id) = state.layer(&key).unwrap().texture else {
                assert_eq!(name, "page", "missing snapshot: {name}");
                continue;
            };
            snapshots.push((id, expected));
        }
        for _ in 0..2 {
            check_report(&runner.soft.render_frame(&frame).report).unwrap();
            if let Some(gpu) = &mut runner.gpu {
                check_report(&gpu.render_frame(&frame).unwrap().report).unwrap();
            }
            for (id, expected) in &snapshots {
                assert_eq!(&runner.soft.snapshot_surface(*id).unwrap().rgba, expected);
                if let Some(gpu) = &mut runner.gpu {
                    assert_eq!(&gpu.read_snapshot(*id).unwrap().rgba, expected);
                }
            }
        }
    }
    let end = vm.tick_at(pages.len() as u32 * 16, &InputTimeline::new());
    assert!(end.main_finished && end.errors.is_empty());
    assert!(vm.unimplemented_cmds().is_empty());
}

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
        code.inst
            .extend_from_slice(&[opcode, args.len() as u8, 0, 0]);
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
            code.args_index
                .extend_from_slice(&(payload.len() as u32).to_le_bytes());
            code.args_index
                .extend_from_slice(&(code.args_data.len() as u32).to_le_bytes());
            code.args_data.extend_from_slice(payload);
        }
        code.count += 1;
        code.line_numbers
            .extend_from_slice(&code.count.to_le_bytes());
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
    vm.store_mut()
        .declare(sx, ElemType::Int, &[], &Value::Int(-1));
    let id = vm.tables().boot.scripts.len() as u32;
    let table = &vm.tables().boot.yscm;
    let gfx = GfxState::new(
        ParamTable::new(table.clone()),
        GfxConfig::new(Viewport::new(4, 1)),
    );
    let gfx = Rc::new(RefCell::new(gfx));
    let file = cg_missing_asset_probe_script(table, id, sx);
    let scripts = &mut vm.tables_mut().scripts;
    scripts.resize_with(id as usize + 1, || None);
    scripts[id as usize] = Some(Box::new(file));
    vm.set_graphics_host(Box::new(GfxHost::new(gfx)));
    assert!(vm
        .debug_jump_task(yu_vm::task::MAIN_TASK_ID, id, 0)
        .unwrap());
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
