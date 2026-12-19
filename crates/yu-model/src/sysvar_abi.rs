mod decls;

use decls::DECLS;
use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::tables::VarImage;

pub const ABI_VERSION: u32 = 474;
pub const ABI_NAME: &str = "sysvar-abi";
pub const ABI_SOURCE_YCD_SHA256: &str = "ba66d7ecd298782710ab45b00cdd10d3ae6b3c2ac3ad8b0661dfb6ad6f520e96";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SysVarDecl {
    pub name: String,
    pub value_type: u8,
    pub dims: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct SysVarTable {
    pub decls: Vec<SysVarDecl>,
}

impl SysVarTable {
    pub fn builtin_abi() -> Self {
        Self {
            decls: DECLS
                .iter()
                .map(|(name, value_type, dims)| SysVarDecl {
                    name: (*name).to_string(),
                    value_type: *value_type,
                    dims: dims.to_vec(),
                })
                .collect(),
        }
    }

    pub fn id(&self, name: &str) -> Option<u16> {
        self.decls.iter().position(|d| d.name == name).map(|i| i as u16)
    }

    pub fn get(&self, id: u16) -> Option<&SysVarDecl> {
        self.decls.get(id as usize)
    }

    pub fn len(&self) -> usize {
        self.decls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.decls.is_empty()
    }

    pub fn verify_against_ysvr(&self, vars: &VarImage) -> Result<(), yu_diag::Diag> {
        let mut seen = vec![false; self.len()];
        for rec in vars.records.iter().filter(|r| r.kind == 1) {
            let id = rec.var_id as usize;
            if id >= self.len() {
                continue;
            }
            let decl = &self.decls[id];
            if rec.value_type != decl.value_type || rec.dims != decl.dims {
                return Err(mismatch(format!(
                    "id {id} ({}) mismatch: fixed 474 ABI(type {}, dims {:?}) vs ysv(type {}, dims {:?})",
                    decl.name, decl.value_type, decl.dims, rec.value_type, rec.dims
                )));
            }
            seen[id] = true;
        }
        if let Some(missing) = seen.iter().position(|hit| !hit) {
            return Err(mismatch(format!(
                "id {missing} ({}) has no mirror record in ysv",
                self.decls[missing].name
            )));
        }
        Ok(())
    }
}

fn mismatch(detail: String) -> yu_diag::Diag {
    diag::fatal(
        code::table::VERSION,
        Boundary::Table,
        format!("system variable ABI validation failed: {detail} (DIV-RT-016)"),
    )
    .at_table("ysv.ybn")
}

pub fn sha256_digest(bytes: &[u8]) -> [u8; 32] {
    use sha2::Digest;

    sha2::Sha256::digest(bytes).into()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;

    format!("{:x}", sha2::Sha256::digest(bytes))
}
