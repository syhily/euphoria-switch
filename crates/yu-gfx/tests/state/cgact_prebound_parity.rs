use yu_gfx::Viewport;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxState;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::CgActCall;
use yu_model::event::Domain;
use yu_model::event::GraphicsHost;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

const CGACT_KEYWORDS: &str = "IDNO IDNO2 ID ID2 ID3 ID4 Z2 SET SET2 SETSTR X Y X2 Y2 SX SY FX FY FX2 FY2 FSX FSY SIZE SIZE2 SIZE3 SIZE4 SIZE5 ROTATION ROTATION2 SAIDO MEIDO SEPIA MERGE MERGE2 TRANSITION TRANSITION2 XOR AND TRIM RESIZE AKARUSA MONO VERTICAL HORIZONTAL MOSAIC BLUR BLUR2 BLUR3 BLUR4 DIFFUSION RASTER RASTER2 RASTER3 REVERSE RECTPAINT RECTPAINT2 RECTPAINT3 WHIRLPOOL BNO TEXT COPY COPY2 SWAP SWAP2 TEXCOPY";
const CG_KEYWORDS: &str = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2";

fn table() -> ParamTable {
    let command = |name: &str, words: &str| {
        let params: Vec<&str> = words.split(' ').collect();
        yu_format::script::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::script::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "FILE")),
                    kind: 0,
                })
                .collect(),
        }
    };
    ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![command("CG", CG_KEYWORDS), command("CGACT", CGACT_KEYWORDS)],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

fn slot(table: &ParamTable, name: &str) -> u8 {
    table
        .params("CGACT")
        .unwrap()
        .iter()
        .position(|p| p.name == name)
        .unwrap() as u8
}

fn arg(table: &ParamTable, name: &str, value: Value) -> ArgValue {
    ArgValue {
        slot: slot(table, name),
        value,
        reference: None,
        offset: false,
        compound: 0,
    }
}

fn build_state(table: &ParamTable) -> GfxState {
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(32, 32)));
    state.create_image(
        &yu_gfx::LayerId::new(b":/W0/A"),
        TextureRef::SolidBlack1x1,
        Some(SizeU32 { width: 8, height: 8 }),
    );
    state.create_image(
        &yu_gfx::LayerId::new(b":/W0/B"),
        TextureRef::SolidBlack1x1,
        Some(SizeU32 { width: 8, height: 8 }),
    );
    state
}

fn compare_cases(cases: Vec<Vec<ArgValue>>) {
    let table = table();
    for case in cases {
        let mut direct = build_state(&table);
        let prebound_state = std::rc::Rc::new(std::cell::RefCell::new(build_state(&table)));
        let mut host = yu_gfx::host::GfxHost::new(prebound_state.clone());
        direct.on_domain(Domain::Graphics, "CGACT", &case, 11, Some(3), Some(9));

        let mut ids = [None; 4];
        let mut id_slots = [0u8; 4];
        let mut idnos = [None; 4];
        let mut idno_slots = [0u8; 4];
        let mut params = Vec::new();
        for a in &case {
            let name = &table.params("CGACT").unwrap()[usize::from(a.slot)].name;
            if let Some(idx) = ["ID", "ID2", "ID3", "ID4"].iter().position(|n| n == name) {
                if let Value::Str(b) = &a.value {
                    ids[idx] = Some(b.as_slice());
                    id_slots[idx] = a.slot;
                }
            } else if let Some(idx) = ["IDNO", "IDNO2", "IDNO3", "IDNO4"].iter().position(|n| n == name) {
                if let Value::Int(v) = &a.value {
                    idnos[idx] = Some(*v);
                    idno_slots[idx] = a.slot;
                }
            } else {
                params.push(a.clone());
            }
        }
        let call = CgActCall {
            ids,
            id_slots,
            idnos,
            idno_slots,
            params: &params,
            frame: 11,
            script: Some(3),
            pc: Some(9),
        };
        host.apply_cgact_prebound(&call);
        let prebound = prebound_state.borrow();
        assert_eq!(
            direct.trace_state_snapshot(),
            prebound.trace_state_snapshot(),
            "state mismatch for {case:?}"
        );
        assert_eq!(
            direct.diags.len(),
            prebound.diags.len(),
            "diag count mismatch for {case:?}: direct={:?} prebound={:?}",
            direct.diags.values().map(|d| (&d.code, &d.detail)).collect::<Vec<_>>(),
            prebound
                .diags
                .values()
                .map(|d| (&d.code, &d.detail))
                .collect::<Vec<_>>()
        );
        let d1: Vec<_> = direct
            .diags
            .values()
            .map(|d| (d.code.as_str(), d.detail.as_str(), d.severity, d.count))
            .collect();
        let d2: Vec<_> = prebound
            .diags
            .values()
            .map(|d| (d.code.as_str(), d.detail.as_str(), d.severity, d.count))
            .collect();
        assert_eq!(d1, d2, "diag mismatch for {case:?}: d1={d1:?} d2={d2:?}");
        let f1 = direct.frame();
        let f2 = prebound.frame();
        assert_eq!(
            f1.passes.len(),
            f2.passes.len(),
            "pass count mismatch for {case:?}: f1_ops={:?} f2_ops={:?}",
            f1.passes.iter().map(|p| &p.ops).collect::<Vec<_>>(),
            f2.passes.iter().map(|p| &p.ops).collect::<Vec<_>>()
        );
        for (l1, l2) in f1.layers.iter().zip(f2.layers.iter()) {
            assert_eq!(l1.texture, l2.texture);
            assert_eq!(l1.alpha, l2.alpha);
            assert_eq!(l1.image_size(), l2.image_size());
        }
    }
}

#[test]
fn prebound_cgact_matches_domain_dispatch_for_all_actions() {
    let table = table();
    let mut cases = Vec::new();
    let actions: Vec<&str> = CGACT_KEYWORDS
        .split(' ')
        .filter(|n| {
            !matches!(
                *n,
                "ID" | "ID2"
                    | "ID3"
                    | "ID4"
                    | "Z2"
                    | "SET"
                    | "SET2"
                    | "SETSTR"
                    | "X"
                    | "Y"
                    | "X2"
                    | "Y2"
                    | "SX"
                    | "SY"
                    | "FX"
                    | "FY"
                    | "FX2"
                    | "FY2"
                    | "FSX"
                    | "FSY"
                    | "BNO"
            )
        })
        .collect();
    for act in &actions {
        let val = if matches!(*act, "SIZE4") { 4 } else { 1 };
        cases.push(vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "ID2", Value::Str(b"B".to_vec())),
            arg(&table, act, Value::Int(val)),
            arg(&table, "SET", Value::Int(128)),
            arg(&table, "X", Value::Int(2)),
            arg(&table, "Y", Value::Int(1)),
        ]);
    }
    for id2 in [None, Some(Value::Str(b"B".to_vec()))] {
        let mut c = vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "SIZE4", Value::Int(4)),
        ];
        if let Some(v) = id2 {
            c.push(arg(&table, "ID2", v));
        }
        cases.push(c);
    }
    cases.extend([
        vec![arg(&table, "ID", Value::Str(b"A".to_vec()))],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "X", Value::Int(9999)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "FX", Value::Int(150)),
            arg(&table, "X", Value::Int(3)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "X", Value::Int(3)),
            arg(&table, "FX", Value::Int(150)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "SIZE4", Value::Str(b"x".to_vec())),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "SIZE4", Value::Float(1.0)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "SIZE4", Value::Float(1.5)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "SIZE4", Value::Int(0)),
            arg(&table, "SIZE2", Value::Int(1)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "SIZE4", Value::Int(0)),
            arg(&table, "SIZE2", Value::Int(0)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"B".to_vec())),
            arg(&table, "COPY", Value::Int(1)),
            arg(&table, "ID2", Value::Str(b"A".to_vec())),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"has space".to_vec())),
            arg(&table, "SIZE4", Value::Int(4)),
        ],
        vec![
            arg(&table, "ID2", Value::Str(b"B".to_vec())),
            arg(&table, "SIZE4", Value::Int(4)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"MISSING".to_vec())),
            arg(&table, "SIZE4", Value::Int(4)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "ID3", Value::Str(b"B".to_vec())),
            arg(&table, "SIZE", Value::Int(1)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "BNO", Value::Int(0)),
        ],
        vec![
            arg(&table, "ID", Value::Str(b"A".to_vec())),
            arg(&table, "BNO", Value::Int(3)),
        ],
    ]);
    compare_cases(cases);
}
