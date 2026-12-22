#![allow(clippy::unwrap_used)]

use yu_vm::case_tables::CaseTables;
use yu_vm::case_tables::hantozen;
use yu_vm::case_tables::zentohan;

#[test]
fn tables_have_official_sizes() {
    let t = CaseTables::get();
    assert_eq!(t.ascii_full.len(), 95);
    assert_eq!(t.kana_half.len(), 63);
    assert_eq!(t.wide_to_narrow.len(), 126);
    assert_eq!(t.ascii_full[0], 0x8140, "ASCII 空格 → 全角空格");
    assert_eq!(
        &t.ascii_full[26..33],
        &[0x8146, 0x8147, 0x8183, 0x8181, 0x8184, 0x8148, 0x8197],
        "ASCII punctuation matches the 0474 engine table"
    );
}

#[test]
fn hantozen_ascii_and_halfwidth_katakana() {
    assert_eq!(hantozen(b"A"), vec![0x82, 0x60]);
    assert_eq!(hantozen(b"1"), vec![0x82, 0x50]);

    assert_eq!(hantozen(&[0xb1]), vec![0x83, 0x41]);

    assert_eq!(hantozen(&[0x82, 0xa0]), vec![0x82, 0xa0]);
}

#[test]
fn zentohan_reverses_both_tables() {
    assert_eq!(zentohan(&[0x82, 0x60]), b"A".to_vec());
    assert_eq!(zentohan(&[0x83, 0x41]), vec![0xb1]);

    assert_eq!(zentohan(&[0x88, 0x9f]), vec![0x88, 0x9f]);

    assert_eq!(zentohan(b"abc"), b"abc".to_vec());
}
