use yu_format::script::yscm::KEY_TABLE_BYTES;
use yu_format::script::yscm::MESSAGE_COUNT;
use yu_format::script::ystb::Segments;
use yu_vm::BootConfig;
use yu_vm::Vm;

const GO: u8 = 2;

const TASK: u8 = 77;

const WAIT: u8 = 9;

fn literal(text: &str) -> Vec<u8> {
    let encoded = yu_format::codec::encode(text, b"test").unwrap();
    let mut out = vec![0x4d];
    out.extend_from_slice(&u16::try_from(encoded.len() + 2).unwrap().to_le_bytes());
    out.push(b'"');
    out.extend_from_slice(&encoded);
    out.push(b'"');
    out
}

fn int32(n: i32) -> Vec<u8> {
    let mut out = vec![0x49, 4, 0];
    out.extend_from_slice(&n.to_le_bytes());
    out
}

type ArgSpec = (&'static str, u8, u8);

type CoreSpec = (&'static str, &'static [ArgSpec]);

fn task_table() -> Vec<u8> {
    const CORE: [CoreSpec; 15] = [
        ("GOSUB", &[("#", 1, 0)]),
        ("RETURN", &[("RINT", 0, 0)]),
        ("GO", &[("#", 2, 0)]),
        ("IF", &[]),
        ("ELSE", &[]),
        ("IFBLEND", &[]),
        ("IFEND", &[]),
        ("LOOP", &[("SET", 3, 0)]),
        ("LOOPEND", &[]),
        ("WAIT", &[("FRAME", 0, 1), ("TIME", 0, 1)]),
        ("LET", &[]),
        ("INT", &[("SET", 3, 0)]),
        ("FLT", &[("SET", 3, 0)]),
        ("STR", &[("SET", 3, 0)]),
        ("END", &[("RESTART", 0, 3)]),
    ];
    let task: &[ArgSpec] = &[("ID", 1, 0), ("RESTART", 0, 3)];
    let mut out = b"YSCM".to_vec();
    out.extend_from_slice(&474u32.to_le_bytes());
    out.extend_from_slice(&u32::from(TASK + 1).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for index in 0..=TASK {
        let placeholder = format!("CMD{index}");
        let (name, args): (&str, &[ArgSpec]) = match CORE.get(usize::from(index)) {
            Some((name, args)) => (name, args),
            None if index == TASK => ("TASK", task),
            None => (&placeholder, &[]),
        };
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.push(u8::try_from(args.len()).unwrap());
        for (arg, flag, kind) in args {
            out.extend_from_slice(arg.as_bytes());
            out.extend_from_slice(&[0, *flag, *kind]);
        }
    }
    out.resize(out.len() + MESSAGE_COUNT + KEY_TABLE_BYTES, 0);
    out
}

fn script(restart: Option<i32>) -> Segments {
    let mut segs = Segments {
        version: 474,
        count: 0,
        inst: Vec::new(),
        args_index: Vec::new(),
        args_data: Vec::new(),
        line_numbers: Vec::new(),
        tail_word: 0,
        trailing: Vec::new(),
    };
    let mut emit = |op: u8, windows: &[(u8, Vec<u8>)]| {
        segs.inst.extend_from_slice(&[op, windows.len() as u8, 0, 0]);
        for (slot, payload) in windows {
            segs.args_index.extend_from_slice(&[*slot, 0, 0, 0]);
            segs.args_index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            segs.args_index
                .extend_from_slice(&u32::try_from(segs.args_data.len()).unwrap().to_le_bytes());
            segs.args_data.extend_from_slice(payload);
        }
        segs.count += 1;
        segs.line_numbers.extend_from_slice(&segs.count.to_le_bytes());
    };
    emit(WAIT, &[(0, int32(1))]);
    let mut windows = vec![(0, literal("SYSTEM"))];
    if let Some(restart) = restart {
        windows.push((1, int32(restart)));
    }
    emit(TASK, &windows);
    emit(WAIT, &[(0, int32(1))]);
    emit(GO, &[(0, literal("IDLE"))]);
    segs
}

fn label_record(out: &mut Vec<u8>, name: &[u8], pc: u32) {
    out.push(u8::try_from(name.len()).unwrap());
    out.extend_from_slice(name);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&pc.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
}

fn build_vm(restart: Option<i32>) -> Vm {
    let mut ysl = Vec::new();
    ysl.extend_from_slice(b"YSLB");
    ysl.extend_from_slice(&474u32.to_le_bytes());
    ysl.extend_from_slice(&2u32.to_le_bytes());
    ysl.resize(ysl.len() + yu_format::script::yslb::HASH_BLOCK_BYTES, 0);
    label_record(&mut ysl, b"SYSTEM_START", 0);
    label_record(&mut ysl, b"IDLE", 2);

    let mut src = yu_test_support::synthetic::engine_vm_source();
    src.insert(b"ysbin/ysc.ybn", task_table()).unwrap();
    src.insert(b"ysbin/ysl.ybn", ysl).unwrap();
    src.insert(
        b"ysbin/yst00000.ybn",
        yu_test_support::encrypt_segments(&script(restart), 474, &yu_format::key::SCRIPT_KEY),
    )
    .unwrap();
    let cfg = BootConfig {
        script_key: yu_format::key::SCRIPT_KEY,
        ..BootConfig::default()
    };
    Vm::boot(Box::new(src), cfg).unwrap()
}

fn logical_frames(restart: Option<i32>) -> u32 {
    let mut vm = build_vm(restart);
    let mut frames = 0;
    for _ in 0..6 {
        let report = vm.tick(&Default::default());
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        frames += report.logical_frames;
    }
    let diags = vm.outbox.take_diags();
    assert!(diags.is_empty(), "TASK[RESTART] must not report diagnostics: {diags:?}");
    frames
}

#[test]
fn task_restart_requests_an_extra_frame_whenever_the_slot_is_present() {
    let absent = logical_frames(None);
    assert_eq!(
        logical_frames(Some(1)),
        absent + 1,
        "RESTART=1 requests one extra frame"
    );
    assert_eq!(
        logical_frames(Some(0)),
        absent + 1,
        "the official handler tests only the presence flag of slot 37, so RESTART=0 also requests an extra frame"
    );
}
