#![allow(clippy::unwrap_used)]

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

fn sample() -> Diag {
    Diag::fatal(code::vfs::YPF_BAD_INDEX, Boundary::Data)
        .at_data(b"bn.ypf".as_slice(), 0x24)
        .with_detail("index does not close")
        .caused_by(
            Diag::recoverable(code::vfs::MISSING, Boundary::Data)
                .at_data(vec![0x83, 0x5c, 0xff], 7)
                .with_detail("entry not found"),
        )
}

#[test]
fn display_keeps_causal_chain() {
    let text = sample().to_string();
    assert!(text.contains("vfs.ypf.bad_index"));
    assert!(text.contains("caused by"));
    assert!(text.contains("vfs.missing"));
}

#[test]
fn all_codes_are_registered() {
    for c in code::ALL_CODES {
        assert!(code::is_registered(c), "unregistered: {c}");
    }
}
