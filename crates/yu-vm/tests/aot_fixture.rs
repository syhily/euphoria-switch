#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use yu_format::Codec;
use yu_model::tables::LabelTable;
use yu_model::tables::ScriptFile;
use yu_vfs::DirSource;
use yu_vm::BootConfig;
use yu_vm::Vm;

struct TempDir(PathBuf);

impl TempDir {
    fn fresh() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        Self(std::env::temp_dir().join(format!("yu-aot-fixture-{}-{nanos}", std::process::id())))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn generated_fixture_boots_and_loads_script() {
    let root = TempDir::fresh();
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_aot-fixture"))
        .arg(&root.0)
        .status()
        .expect("run aot-fixture");
    assert!(status.success(), "aot-fixture exited with {status}");

    let source = DirSource::open(&root.0, Codec::Cp932).expect("open fixture dir");
    let cfg = BootConfig {
        script_key: yu_format::key::SCRIPT_KEY,
        record_events: false,
        ..BootConfig::default()
    };
    Vm::boot(Box::new(source), cfg).expect("fixture boots");

    let ysl = std::fs::read(root.0.join("ysbin/ysl.ybn")).expect("read ysl.ybn");
    let labels = LabelTable::from_format(
        yu_format::script::yslb::YslLabels::parse(&ysl, b"ysbin/ysl.ybn").expect("parse ysl.ybn"),
    )
    .expect("label table");
    let entry = labels.get("SYSTEM_START").expect("entry label present");
    assert_eq!(entry.script_id, 0);
    assert_eq!(entry.pc, 0);

    let bytes = std::fs::read(root.0.join("ysbin/yst00000.ybn")).expect("read script");
    let script = ScriptFile::parse(0, &bytes, yu_format::key::SCRIPT_KEY).expect("parse script");
    assert!(script.group_count() > 200, "script covers the hot profile pcs");
}
