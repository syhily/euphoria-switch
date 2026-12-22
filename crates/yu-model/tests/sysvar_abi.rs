#![allow(clippy::unwrap_used)]

use yu_model::sysvar_abi::ABI_VERSION;
use yu_model::sysvar_abi::SysVarTable;
use yu_model::sysvar_abi::sha256_hex;
use yu_model::tables::VarImage;

#[test]
fn sha256_known_vector() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn builtin_abi_has_expected_slots() {
    let t = SysVarTable::builtin_abi();
    assert_eq!(ABI_VERSION, 474);
    assert_eq!(t.len(), 526);
    assert_eq!(t.id("_TIME"), Some(0));
    assert_eq!(t.get(1).unwrap().dims, vec![5]);
    assert_eq!(t.id("_PAI"), Some(10));
    assert_eq!(t.id("_LC"), Some(48));
    assert_eq!(t.id("_PINT"), Some(50));
    assert_eq!(t.id("_KEY_A"), Some(145));
    assert_eq!(t.id("_KEY_ANY"), Some(253));
    assert_eq!(t.id("_PAD_BUTTON"), Some(258));
    assert_eq!(t.id("_CODE_PAD_BUTTON"), Some(525));
    assert_eq!(t.get(48).unwrap().value_type, 1);
}

#[test]
fn fixed_abi_validates_ysv_and_rejects_mismatch() {
    let table = SysVarTable::builtin_abi();
    let records = table
        .decls
        .iter()
        .enumerate()
        .map(|(i, d)| yu_model::tables::VarRecord {
            kind: 1,
            group: 0,
            script_id: 0,
            var_id: i as u16,
            value_type: d.value_type,
            dims: d.dims.clone(),
            init: yu_model::tables::VarInit::None,
        })
        .collect();
    let mut vars = VarImage {
        version: ABI_VERSION,
        records,
    };
    table.verify_against_ysvr(&vars).unwrap();
    vars.records[0].dims = vec![99];
    assert!(table.verify_against_ysvr(&vars).is_err());
}
