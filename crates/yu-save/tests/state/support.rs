use std::path::Path;
use std::path::PathBuf;

use yu_vm::event::VarSnapshot;
use yu_vm::value::ElemType;
use yu_vm::value::Value;

pub(crate) fn temp_root(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(name)
}

pub(crate) fn int_snapshot(vals: &[i64], dims: &[u32]) -> VarSnapshot {
    VarSnapshot {
        ty: ElemType::Int,
        dims: dims.to_vec(),
        data: vals.iter().map(|&v| Value::Int(v)).collect(),
    }
}
