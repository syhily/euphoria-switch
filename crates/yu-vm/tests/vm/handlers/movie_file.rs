#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::io::Read;
use std::rc::Rc;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_format::script::yscm::KEY_TABLE_BYTES;
use yu_format::script::yscm::MESSAGE_COUNT;
use yu_format::script::ystb::Segments;
use yu_format::source::ReadSeek;
use yu_model::code;
use yu_model::event::MovieGeometry;
use yu_model::event::MovieHost;
use yu_vfs::key::LookupKey;
use yu_vm::BootConfig;
use yu_vm::Vm;

const MOVIE: u8 = 54;

const WAIT: u8 = 9;

const MPEG_PACK_HEADER: &[u8] = &[0x00, 0x00, 0x01, 0xba, 0x21, 0x00, 0x01, 0x00, 0x01, 0x80, 0x05, 0x7d];

type CommandSpec = (&'static str, Vec<(&'static str, u8, u8)>);

type CoreSpec = (&'static str, &'static [(&'static str, u8, u8)]);

#[derive(Clone, Default)]
struct OpenLog {
    owned: Vec<(Vec<u8>, usize)>,

    streamed: Vec<(Vec<u8>, u64, [u8; 5])>,

    borrowed: usize,
}

struct Recorder(Rc<RefCell<OpenLog>>);

impl MovieHost for Recorder {
    fn open(&mut self, _file: &[u8], _bytes: &[u8]) -> Result<(), Diag> {
        self.0.borrow_mut().borrowed += 1;
        Ok(())
    }

    fn open_owned(&mut self, file: &[u8], bytes: Vec<u8>) -> Result<(), Diag> {
        self.0.borrow_mut().owned.push((file.to_vec(), bytes.len()));
        Ok(())
    }

    fn open_reader(&mut self, file: &[u8], mut reader: Box<dyn ReadSeek>, len: u64) -> Result<(), Diag> {
        let mut head = [0u8; 5];
        reader
            .read_exact(&mut head)
            .map_err(|e| Diag::recoverable("movie.decode", Boundary::Script).with_detail(e.to_string()))?;
        self.0.borrow_mut().streamed.push((file.to_vec(), len, head));
        Ok(())
    }

    fn set_playing(&mut self, _playing: bool) -> Result<(), Diag> {
        Ok(())
    }

    fn set_volume(&mut self, _volume: i64) {}

    fn set_geometry(&mut self, _geometry: MovieGeometry) {}

    fn close(&mut self) {}
}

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

fn movie_table() -> Vec<u8> {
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
    let commands: Vec<CommandSpec> = CORE
        .iter()
        .map(|(name, args)| (*name, args.to_vec()))
        .chain((CORE.len()..usize::from(MOVIE)).map(|i| (placeholder(i), Vec::new())))
        .chain(std::iter::once((
            "MOVIE",
            vec![
                ("FILE", 1, 0),
                ("PLAY", 0, 0),
                ("X", 0, 2),
                ("Y", 0, 2),
                ("SX", 0, 2),
                ("SY", 0, 2),
                ("VOLUME", 0, 0),
            ],
        )))
        .collect();
    let mut out = b"YSCM".to_vec();
    out.extend_from_slice(&474u32.to_le_bytes());
    out.extend_from_slice(&u32::try_from(commands.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for (name, args) in &commands {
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

fn placeholder(i: usize) -> &'static str {
    Box::leak(format!("CMD{i}").into_boxed_str())
}

fn boot_config() -> BootConfig {
    BootConfig {
        script_key: yu_format::key::SCRIPT_KEY,
        ..BootConfig::default()
    }
}

fn attach_recorder(vm: &mut Vm) -> Rc<RefCell<OpenLog>> {
    let log = Rc::new(RefCell::new(OpenLog::default()));
    vm.hosts.set_movie_host(Box::new(Recorder(Rc::clone(&log))));
    log
}

fn populate(insert: &mut dyn FnMut(&[u8], Vec<u8>), movie: &str) {
    insert(b"ysbin/ysc.ybn", movie_table());
    insert(b"ysbin/ysl.ybn", system_labels());
    insert(
        b"ysbin/yst00000.ybn",
        yu_test_support::encrypt_segments(&movie_segments(movie), 474, &yu_format::key::SCRIPT_KEY),
    );
    insert(b"pac/op.ypf", MPEG_PACK_HEADER.to_vec());
}

fn materialize(src: &dyn yu_vfs::DataSource, dir: &LookupKey, out: &mut dyn FnMut(&[u8], Vec<u8>)) {
    for entry in src.list(dir).unwrap() {
        let raw = if dir.is_root() {
            entry.name.clone()
        } else {
            [dir.as_bytes(), b"/", &entry.name[..]].concat()
        };
        match entry.kind {
            yu_vfs::EntryKind::Dir => materialize(src, &LookupKey::new(&raw).unwrap(), out),
            yu_vfs::EntryKind::File => out(&raw, src.open(&LookupKey::new(&raw).unwrap()).unwrap()),
        }
    }
}

fn build_vm(movie: &str) -> (Vm, Rc<RefCell<OpenLog>>) {
    let mut src = yu_test_support::synthetic::engine_vm_source();
    populate(&mut |raw, bytes| src.insert(raw, bytes).unwrap(), movie);
    let mut vm = Vm::boot(Box::new(src), boot_config()).unwrap();
    let log = attach_recorder(&mut vm);
    (vm, log)
}

fn system_labels() -> Vec<u8> {
    let mut ysl = Vec::new();
    ysl.extend_from_slice(b"YSLB");
    ysl.extend_from_slice(&474u32.to_le_bytes());
    ysl.extend_from_slice(&1u32.to_le_bytes());
    ysl.resize(ysl.len() + yu_format::script::yslb::HASH_BLOCK_BYTES, 0);
    ysl.push(u8::try_from(b"SYSTEM_START".len()).unwrap());
    ysl.extend_from_slice(b"SYSTEM_START");
    ysl.extend_from_slice(&0u32.to_le_bytes());
    ysl.extend_from_slice(&0u32.to_le_bytes());
    ysl.extend_from_slice(&0u16.to_le_bytes());
    ysl.extend_from_slice(&[0, 0]);
    ysl
}

fn movie_segments(movie: &str) -> Segments {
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
    let mut emit = |op: u8, windows: &[(u8, u16, Vec<u8>)]| {
        segs.count += 1;
        segs.line_numbers.extend_from_slice(&segs.count.to_le_bytes());
        segs.inst.extend_from_slice(&[op, windows.len() as u8, 0, 0]);
        for (kind, ty, payload) in windows {
            segs.args_index.extend_from_slice(&[*kind, 0]);
            segs.args_index.extend_from_slice(&ty.to_le_bytes());
            segs.args_index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            segs.args_index
                .extend_from_slice(&u32::try_from(segs.args_data.len()).unwrap().to_le_bytes());
            segs.args_data.extend_from_slice(payload);
        }
    };
    emit(WAIT, &[(0, 1, int32(1))]);
    emit(MOVIE, &[(0, 3, literal(movie)), (1, 1, int32(1))]);
    emit(WAIT, &[(0, 1, int32(1))]);
    segs
}

#[test]
fn movie_file_hands_the_loose_bytes_to_the_backend_by_ownership() {
    let (mut vm, log) = build_vm("pac/op.ypf");
    for _ in 0..3 {
        vm.tick(&Default::default());
    }

    assert_eq!(vm.media.movie_state().file, Some(b"pac/op.ypf".to_vec()));
    assert!(vm.media.movie_state().playing);
    let log = log.borrow();
    assert_eq!(log.borrowed, 0, "the backend must receive the bytes by ownership");
    assert_eq!(log.owned, vec![(b"pac/op.ypf".to_vec(), MPEG_PACK_HEADER.len())]);
    assert!(
        !vm.outbox.diags().iter().any(|d| d.code == code::rt::MOVIE_FILE),
        "a readable MPEG-PS .ypf must not be reported missing: {:?}",
        vm.outbox.diags()
    );
}

#[test]
fn movie_file_reports_a_missing_file_and_stays_out_of_movie_mode() {
    let (mut vm, log) = build_vm("pac/missing.ypf");
    for _ in 0..3 {
        vm.tick(&Default::default());
    }

    assert_eq!(vm.media.movie_state().file, None);
    assert!(log.borrow().owned.is_empty());
    assert!(
        vm.outbox.diags().iter().any(|d| d.code == code::rt::MOVIE_FILE),
        "a missing movie must be reported: {:?}",
        vm.outbox.diags()
    );
}

#[test]
fn movie_file_streams_a_loose_file_from_a_directory_source() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-tmp")
        .join(format!("yu-vm-movie-reader-{}", std::process::id()));
    let mem = yu_test_support::synthetic::engine_vm_source();
    materialize(&mem, &LookupKey::root(), &mut |raw, bytes| {
        let path = root.join(String::from_utf8_lossy(raw).as_ref());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    });
    populate(
        &mut |raw, bytes| {
            let path = root.join(String::from_utf8_lossy(raw).as_ref());
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        },
        "pac/op.ypf",
    );
    let mut vm = Vm::boot(Box::new(yu_vfs::DirSource::open(&root).unwrap()), boot_config()).unwrap();
    let log = attach_recorder(&mut vm);
    for _ in 0..3 {
        vm.tick(&Default::default());
    }

    let log = log.borrow();
    assert_eq!(
        log.owned,
        Vec::<(Vec<u8>, usize)>::new(),
        "a directory source never hands the whole file"
    );
    assert_eq!(log.borrowed, 0);
    assert_eq!(
        log.streamed,
        vec![(
            b"pac/op.ypf".to_vec(),
            MPEG_PACK_HEADER.len() as u64,
            MPEG_PACK_HEADER[..5].try_into().unwrap()
        )]
    );
    assert!(
        !vm.outbox.diags().iter().any(|d| d.code == code::rt::MOVIE_FILE),
        "{:?}",
        vm.outbox.diags()
    );

    std::fs::remove_dir_all(&root).ok();
}
