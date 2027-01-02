use std::path::Path;

use yu_format::script::ystb::Segments;

pub const VERSION: u32 = 474;
pub const SCRIPT_KEY: [u8; 4] = yu_format::key::SCRIPT_KEY;
const ENTRY_LABEL: &[u8] = b"SYSTEM_START";
const SUB_LABEL: &[u8] = b"SUB";
const SCRIPT_NAME: &[u8] = b"yst00000.ybn";
const GOSUB: u8 = 0;
const RETURN: u8 = 1;
const IF: u8 = 3;
const IFEND: u8 = 6;
const LOOP: u8 = 7;
const LOOPEND: u8 = 8;
const LET: u8 = 10;
const VARACT: u8 = 15;
const VARINFO: u8 = 16;
const CG: u8 = 17;
const CGACT: u8 = 18;

fn commands() -> Vec<(&'static str, Vec<(&'static str, u8)>)> {
    let plain: Vec<&str> = vec![
        "GOSUB", "RETURN", "GO", "IF", "ELSE", "IFBLEND", "IFEND", "LOOP", "LOOPEND", "WAIT", "LET", "INT", "FLT",
        "STR", "END",
    ];
    let mut out: Vec<(&'static str, Vec<(&'static str, u8)>)> = plain.into_iter().map(|n| (n, vec![])).collect();
    out.push(("VARACT", vec![("A", 0), ("B", 0), ("PUSH", 0), ("POP", 0)]));
    out.push(("VARINFO", vec![("SET", 0), ("DST", 0), ("TYPE", 0)]));
    out.push(("CG", vec![("ID", 1), ("Z", 0), ("FILE", 1)]));
    out.push(("CGACT", vec![("ID", 1), ("X", 0)]));
    out
}

pub(crate) fn header(magic: &[u8; 4], count: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(magic);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

fn header12(magic: &[u8; 4], count: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(magic);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out
}

fn ysc() -> Vec<u8> {
    let table = commands();
    let mut out = header(b"YSCM", table.len() as u32);
    for (name, args) in &table {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.push(u8::try_from(args.len()).expect("argc fits u8"));
        for (arg, flag) in args {
            out.extend_from_slice(arg.as_bytes());
            out.extend_from_slice(&[0, *flag, 0]);
        }
    }
    out.resize(
        out.len() + yu_format::script::yscm::MESSAGE_COUNT + yu_format::script::yscm::KEY_TABLE_BYTES,
        0,
    );
    out
}

fn label_record(out: &mut Vec<u8>, name: &[u8], pc: u32) {
    out.push(u8::try_from(name.len()).expect("label fits u8"));
    out.extend_from_slice(name);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&pc.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
}

fn ysl(sub_pc: u32) -> Vec<u8> {
    let mut out = header12(b"YSLB", 2);
    out.resize(out.len() + yu_format::script::yslb::HASH_BLOCK_BYTES, 0);
    label_record(&mut out, ENTRY_LABEL, 0);
    label_record(&mut out, SUB_LABEL, sub_pc);
    out
}

fn ysv() -> Vec<u8> {
    let sysvars = yu_model::sysvar_abi::SysVarTable::builtin_abi();
    let mut out = Vec::new();
    out.extend_from_slice(b"YSVR");
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(
        &u16::try_from(sysvars.len())
            .expect("sysvar count fits u16")
            .to_le_bytes(),
    );
    for (id, decl) in sysvars.decls.iter().enumerate() {
        out.push(1);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(id as u16).to_le_bytes());
        out.push(decl.value_type);
        out.push(u8::try_from(decl.dims.len()).expect("dims fit u8"));
        for &dim in &decl.dims {
            out.extend_from_slice(&dim.to_le_bytes());
        }
        match decl.value_type {
            1 | 2 => out.extend_from_slice(&[0; 8]),
            3 => out.extend_from_slice(&[0; 2]),
            _ => {}
        }
    }
    out
}

fn yst_list() -> Vec<u8> {
    let mut out = header12(b"YSTL", 1);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(SCRIPT_NAME.len() as u32).to_le_bytes());
    out.extend_from_slice(SCRIPT_NAME);
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

fn yscfg() -> Vec<u8> {
    let mut out = vec![0u8; 0x52];
    out[0..4].copy_from_slice(b"YSCF");
    out[4..8].copy_from_slice(&VERSION.to_le_bytes());
    out[0x10..0x14].copy_from_slice(&1280u32.to_le_bytes());
    out[0x14..0x18].copy_from_slice(&720u32.to_le_bytes());
    out[0x4c..0x4e].copy_from_slice(&4u16.to_le_bytes());
    out[0x4e..0x52].copy_from_slice(b"aot\0");
    out
}

#[derive(Clone)]
enum Win {
    Payload(u8, Vec<u8>),
    Target(u8, u32),
}

impl Win {
    fn kind(&self) -> u8 {
        match self {
            Win::Payload(kind, _) | Win::Target(kind, _) => *kind,
        }
    }
}

fn var(op: u8, space: u8, id: u16) -> Vec<u8> {
    let [lo, hi] = id.to_le_bytes();
    vec![op, 3, 0, space, lo, hi]
}

fn at(op: u8, id: u16) -> Vec<u8> {
    var(op, 0x40, id)
}

fn dollar(op: u8, id: u16) -> Vec<u8> {
    var(op, 0x24, id)
}

fn int8(n: u8) -> Vec<u8> {
    vec![0x42, 1, 0, n]
}

fn int32(n: i32) -> Vec<u8> {
    let mut out = vec![0x49, 4, 0];
    out.extend_from_slice(&n.to_le_bytes());
    out
}

fn literal(text: &str) -> Vec<u8> {
    let mut out = vec![0x4d];
    out.extend_from_slice(&u16::try_from(text.len() + 2).expect("literal fits u16").to_le_bytes());
    out.extend_from_slice(format!("\"{text}\"").as_bytes());
    out
}

const PLUS: [u8; 3] = [0x2b, 0, 0];
const MINUS: [u8; 3] = [0x2d, 0, 0];
const MUL: [u8; 3] = [0x2a, 0, 0];
const COMMA: [u8; 3] = [0x2c, 0, 0];
const CLOSE: [u8; 3] = [0x29, 0, 0];
const EQ: [u8; 3] = [0x3d, 0, 0];

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

struct Script {
    code: Segments,
}

impl Script {
    fn new() -> Self {
        Self {
            code: Segments {
                version: VERSION,
                count: 0,
                inst: vec![],
                args_index: vec![],
                args_data: vec![],
                line_numbers: vec![],
                tail_word: 0,
                trailing: vec![],
            },
        }
    }

    fn pc(&self) -> u32 {
        self.code.count
    }

    fn emit(&mut self, opcode: u8, windows: &[Win]) {
        self.code.inst.extend_from_slice(&[opcode, windows.len() as u8, 0, 0]);
        for win in windows {
            self.code.args_index.extend_from_slice(&[win.kind(), 0, 0, 0]);
            match win {
                Win::Payload(_, payload) => {
                    self.code
                        .args_index
                        .extend_from_slice(&(payload.len() as u32).to_le_bytes());
                    self.code
                        .args_index
                        .extend_from_slice(&(self.code.args_data.len() as u32).to_le_bytes());
                    self.code.args_data.extend_from_slice(payload);
                }
                Win::Target(_, pc) => {
                    self.code.args_index.extend_from_slice(&pc.to_le_bytes());
                    self.code.args_index.extend_from_slice(&0u32.to_le_bytes());
                }
            }
        }
        self.code.count += 1;
        self.code.line_numbers.extend_from_slice(&self.code.count.to_le_bytes());
    }

    fn let_op(&mut self, lhs: &[u8], rhs: &[u8]) {
        self.emit(LET, &[Win::Payload(0, lhs.to_vec()), Win::Payload(1, rhs.to_vec())]);
    }

    fn filler(&mut self) {
        let n = i32::try_from(self.pc()).expect("pc fits i32");
        self.let_op(&at(0x56, 1500), &int32(n));
    }

    fn fill_to(&mut self, pc: u32) {
        while self.pc() < pc {
            if self.pc() % 4 == 3 {
                self.emit(RETURN, &[]);
            } else {
                self.filler();
            }
        }
        assert_eq!(self.pc(), pc, "construct overran its slot");
    }
}

fn build_script() -> (Vec<u8>, u32) {
    let sysvars = yu_model::sysvar_abi::SysVarTable::builtin_abi();
    let lc = sysvars.id("_LC").expect("_LC in sysvar ABI");
    let pint = sysvars.id("_PINT").expect("_PINT in sysvar ABI");
    let mut s = Script::new();

    s.fill_to(199);
    let scan_end = s.pc() + 5;
    s.emit(LOOP, &[Win::Payload(0, int8(5)), Win::Target(1, scan_end)]);
    s.let_op(&at(0x56, 1501), &at(0x48, lc));
    s.emit(
        IF,
        &[
            Win::Payload(0, cat(&[&at(0x56, 1502), &at(0x48, lc), &CLOSE, &int8(7), &EQ])),
            Win::Target(1, 0),
            Win::Target(2, scan_end - 1),
        ],
    );
    s.filler();
    s.emit(IFEND, &[]);
    s.emit(LOOPEND, &[]);
    debug_assert_eq!(s.pc(), scan_end + 1);

    s.fill_to(228);
    let affine_end = s.pc() + 2;
    s.emit(LOOP, &[Win::Payload(0, int8(4)), Win::Target(1, affine_end)]);
    s.let_op(
        &cat(&[&at(0x56, 1525), &at(0x48, lc), &CLOSE]),
        &cat(&[&at(0x48, lc), &int8(3), &MUL]),
    );
    s.emit(LOOPEND, &[]);
    debug_assert_eq!(s.pc(), affine_end + 1);

    s.fill_to(242);
    let clear_end = s.pc() + 9;
    s.emit(LOOP, &[Win::Payload(0, int8(5)), Win::Target(1, clear_end)]);
    s.let_op(&at(0x56, 1520), &at(0x48, lc));
    s.let_op(
        &cat(&[&at(0x56, 1521), &at(0x48, 1520), &int8(1), &MINUS, &CLOSE]),
        &int8(0),
    );
    let ints_end = s.pc() + 2;
    s.emit(LOOP, &[Win::Payload(0, int8(3)), Win::Target(1, ints_end)]);
    s.let_op(
        &cat(&[
            &at(0x56, 1522),
            &at(0x48, 1520),
            &int8(1),
            &MINUS,
            &COMMA,
            &at(0x48, lc),
            &CLOSE,
        ]),
        &int8(0),
    );
    s.emit(LOOPEND, &[]);
    let strs_end = s.pc() + 2;
    s.emit(LOOP, &[Win::Payload(0, int8(3)), Win::Target(1, strs_end)]);
    s.let_op(
        &cat(&[
            &dollar(0x56, 1522),
            &at(0x48, 1520),
            &int8(1),
            &MINUS,
            &COMMA,
            &at(0x48, lc),
            &CLOSE,
        ]),
        &literal(""),
    );
    s.emit(LOOPEND, &[]);
    s.emit(LOOPEND, &[]);
    debug_assert_eq!(s.pc(), clear_end + 1);

    s.fill_to(256);
    let rows_end = s.pc() + 7;
    s.emit(LOOP, &[Win::Payload(0, int8(4)), Win::Target(1, rows_end)]);
    s.let_op(
        &at(0x56, 1511),
        &cat(&[&at(0x48, 1510), &at(0x48, lc), &MINUS, &int8(1), &PLUS]),
    );
    s.let_op(
        &at(0x56, 1512),
        &cat(&[&at(0x48, 1510), &at(0x48, lc), &MINUS, &int8(1), &PLUS, &int8(1), &PLUS]),
    );
    let copy_end = s.pc() + 3;
    s.emit(LOOP, &[Win::Payload(0, int8(3)), Win::Target(1, copy_end)]);
    s.let_op(&at(0x56, 1513), &at(0x48, lc));
    s.let_op(
        &cat(&[&at(0x56, 1514), &at(0x48, 1512), &at(0x48, 1513), &CLOSE]),
        &cat(&[&at(0x56, 1514), &at(0x48, 1511), &at(0x48, 1513), &CLOSE]),
    );
    s.emit(LOOPEND, &[]);
    s.emit(LOOPEND, &[]);
    debug_assert_eq!(s.pc(), rows_end + 1);

    s.fill_to(304);
    let if_end = s.pc() + 2;
    s.emit(
        IF,
        &[
            Win::Payload(0, at(0x48, 1500)),
            Win::Target(1, 0),
            Win::Target(2, if_end),
        ],
    );
    s.filler();
    s.emit(IFEND, &[]);

    s.fill_to(342);
    s.emit(GOSUB, &[Win::Payload(0, literal("SUB"))]);
    let sub_pc = s.pc();
    s.fill_to(345);
    debug_assert_eq!(sub_pc, 343);
    s.emit(
        CG,
        &[
            Win::Payload(0, literal("page")),
            Win::Payload(1, int8(0)),
            Win::Payload(2, literal("")),
        ],
    );
    s.emit(CGACT, &[Win::Payload(0, literal("page")), Win::Payload(1, int8(1))]);
    s.emit(
        VARINFO,
        &[
            Win::Payload(0, at(0x56, 1506)),
            Win::Payload(1, at(0x56, 1507)),
            Win::Payload(2, int8(1)),
        ],
    );
    s.fill_to(350);
    s.emit(
        VARACT,
        &[Win::Payload(0, at(0x56, 1504)), Win::Payload(2, at(0x48, 1505))],
    );
    s.let_op(&dollar(0x56, 1500), &cat(&[&literal("a"), &literal("b"), &PLUS]));
    s.let_op(&at(0x56, 1503), &cat(&[&at(0x56, pint), &int8(1), &CLOSE]));

    s.fill_to(406);
    s.let_op(&at(0x56, 1503), &cat(&[&at(0x48, 1500), &at(0x48, 1501), &PLUS]));

    s.fill_to(411);
    let plain_end = s.pc() + 4;
    s.emit(LOOP, &[Win::Payload(0, int8(5)), Win::Target(1, plain_end)]);
    s.emit(
        IF,
        &[
            Win::Payload(0, cat(&[&at(0x56, 1502), &at(0x48, lc), &CLOSE, &int8(9), &EQ])),
            Win::Target(1, 0),
            Win::Target(2, plain_end - 1),
        ],
    );
    s.filler();
    s.emit(IFEND, &[]);
    s.emit(LOOPEND, &[]);
    debug_assert_eq!(s.pc(), plain_end + 1);

    s.fill_to(419);
    (
        crate::encrypt_segments(&s.code, VERSION, &yu_format::key::SCRIPT_KEY),
        sub_pc,
    )
}

pub fn write_aot_fixture(root: &std::path::Path) -> Result<(), String> {
    let ysbin = root.join("ysbin");
    std::fs::create_dir_all(&ysbin).map_err(|e| e.to_string())?;
    let (script, sub_pc) = build_script();
    write(&ysbin, "ysc.ybn", &ysc())?;
    write(&ysbin, "ysl.ybn", &ysl(sub_pc))?;
    write(&ysbin, "ysv.ybn", &ysv())?;
    write(&ysbin, "yst_list.ybn", &yst_list())?;
    write(&ysbin, "yscfg.ybn", &yscfg())?;
    write(&ysbin, std::str::from_utf8(SCRIPT_NAME).expect("ascii"), &script)?;
    Ok(())
}

pub fn write_engine_fixture(root: &std::path::Path) -> Result<(), String> {
    write_aot_fixture(root)?;
    let ysbin = root.join("ysbin");
    write(&ysbin, "ysc.ybn", &crate::synthetic_tables::ysc_engine())?;
    let mut cfg = yscfg();
    cfg[0x1c..0x24].copy_from_slice(&[1, 2, 3, 4, 0, 0, 0, 0]);
    write(&ysbin, "yscfg.ybn", &cfg)?;
    write(root, "yscfg.dat", &cfg)?;
    Ok(())
}

pub fn engine_vm_source() -> yu_vfs::MemSource {
    let mut src = yu_vfs::MemSource::new();
    let (_, sub_pc) = build_script();
    for (name, bytes) in [
        (b"ysbin/ysc.ybn".as_slice(), crate::synthetic_tables::ysc_engine()),
        (b"ysbin/ysl.ybn".as_slice(), ysl(sub_pc)),
        (b"ysbin/ysv.ybn".as_slice(), ysv()),
        (b"ysbin/yst_list.ybn".as_slice(), yst_list()),
        (b"ysbin/yscfg.ybn".as_slice(), yscfg()),
        (b"ysbin/yst00000.ybn".as_slice(), build_script().0),
    ] {
        let mut cfg = bytes;
        if name.ends_with(b"yscfg.ybn") {
            cfg[0x1c..0x24].copy_from_slice(&[1, 2, 3, 4, 0, 0, 0, 0]);
        }
        src.insert(name, cfg).expect("insert synthetic table");
    }
    src
}

pub fn bmp32_bgra(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let row_bytes = width as usize * 4;
    let data_bytes = row_bytes
        .checked_mul(height as usize)
        .expect("bmp pixel count fits usize");
    let mut out = Vec::with_capacity(54 + data_bytes);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + data_bytes) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(-(height as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = pixel(x, y);
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    out
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(dir.join(name), bytes).map_err(|e| format!("{name}: {e}"))
}
