#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use yu_model::tables::LabelTable;
use yu_model::tables::ScriptFile;
use yu_vfs::DataSource;
use yu_vfs::DirSource;

struct TempDir(PathBuf);

impl TempDir {
    fn fresh() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        Self(std::env::temp_dir().join(format!("yu-aot-fixture-bin-{}-{nanos}", std::process::id())))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn binary_writes_bootable_layout_and_hot_profile_script() {
    let root = TempDir::fresh();
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_aot-fixture"))
        .arg(&root.0)
        .status()
        .expect("run aot-fixture");
    assert!(status.success(), "aot-fixture exited with {status}");

    let source = DirSource::open(&root.0).expect("open fixture dir");
    assert!(source.exists(&yu_vfs::LookupKey::new(b"ysbin/ysl.ybn").unwrap()));
    assert!(source.exists(&yu_vfs::LookupKey::new(b"ysbin/yst00000.ybn").unwrap()));

    let ysl = std::fs::read(root.0.join("ysbin/ysl.ybn")).expect("read ysl.ybn");
    let labels = LabelTable::from_format(
        yu_format::script::yslb::YslLabels::parse(&ysl, b"ysbin/ysl.ybn").expect("parse ysl.ybn"),
    )
    .expect("label table");
    let entry = labels.get("SYSTEM_START").expect("entry label present");
    assert_eq!((entry.script_id, entry.pc), (0, 0));

    let bytes = std::fs::read(root.0.join("ysbin/yst00000.ybn")).expect("read script");
    let script = ScriptFile::parse(0, &bytes, yu_format::key::SCRIPT_KEY).expect("parse script");
    assert!(script.group_count() > 200, "script covers the hot profile pcs");
}
