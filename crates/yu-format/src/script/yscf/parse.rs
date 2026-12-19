use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::truncated;
use crate::container::u16_at;
use crate::container::u32_at;
use crate::script::yscf::Yscf;

fn array_field<const N: usize>(origin: &[u8], buf: &[u8], off: usize) -> Result<[u8; N], Diag> {
    buf.get(off..off + N)
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| truncated(origin, off + N, buf.len(), "YSCF field"))
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}

pub(super) fn parse_layout(buf: &[u8], origin: &[u8], version: u32, lenient: bool) -> Result<Yscf, Diag> {
    const WIDTH_OFF: usize = 0x10;
    const FLAG28_OFF: usize = 0x28;
    const TITLE_LEN_OFF: usize = 0x4c;
    const TITLE_OFF: usize = TITLE_LEN_OFF + 2;
    let width = u32_at(buf, WIDTH_OFF);
    let height = u32_at(buf, WIDTH_OFF + 4);
    let flag_28 = u32_at(buf, FLAG28_OFF);
    if buf.len() < TITLE_OFF {
        return Err(truncated(origin, TITLE_OFF, buf.len(), "YSCF header"));
    }
    let declared_title_len = usize::from(u16_at(buf, TITLE_LEN_OFF));
    let check = |bad: bool, at: u64, detail: String| -> Result<(), Diag> {
        if bad {
            Err(Diag::fatal(code::YSCF_FIELD, Boundary::Format)
                .at_data(origin, at)
                .with_detail(detail))
        } else {
            Ok(())
        }
    };
    if width != 0 || height != 0 {
        check(
            width.wrapping_sub(0x80) > 0x1f80,
            WIDTH_OFF as u64,
            format!("screen width {width:#x} outside 0x80..=0x2000 (unsigned engine check)"),
        )?;
        check(
            height.wrapping_sub(0x10) > 0x1ff0,
            (WIDTH_OFF + 4) as u64,
            format!("screen height {height:#x} outside 0x10..=0x2000 (unsigned engine check)"),
        )?;
    }
    check(
        flag_28 > 1,
        FLAG28_OFF as u64,
        format!("switch +0x28 = {flag_28}; only 0/1 allowed"),
    )?;
    if !lenient {
        check(
            declared_title_len > 0x80,
            TITLE_LEN_OFF as u64,
            format!("title length {declared_title_len} exceeds 0x80"),
        )?;
    }
    let title_len = if lenient {
        declared_title_len.min(buf.len().saturating_sub(TITLE_OFF))
    } else {
        declared_title_len
    };
    let end = TITLE_OFF
        .checked_add(title_len)
        .ok_or_else(|| limit(origin, TITLE_OFF as u64, "YSCF title length"))?;
    if end > buf.len() {
        return Err(truncated(origin, end, buf.len(), "YSCF title"));
    }
    if !lenient && buf[end..].iter().any(|&b| b != 0) {
        return Err(Diag::fatal(code::YSCF_FIELD, Boundary::Format)
            .at_data(origin, end as u64)
            .with_detail(format!(
                "474 YSCF layout has {} non-zero trailing bytes after the title",
                buf.len() - end
            )));
    }
    Ok(Yscf {
        version,
        width,
        height,
        flag_18: u32_at(buf, 0x18),
        image_ext_order: array_field(origin, buf, 0x1c)?,
        sound_ext_order: array_field(origin, buf, 0x24)?,
        flag_28,
        switches: array_field(origin, buf, 0x2c)?,
        file_priority_raw: [
            u32_at(buf, 0x2c),
            u32_at(buf, 0x30),
            u32_at(buf, 0x34),
            u32_at(buf, 0x38),
            u32_at(buf, 0x3c),
            u32_at(buf, 0x40),
            u32_at(buf, 0x44),
        ],
        unknown_34: array_field(origin, buf, 0x34)?,
        unknown_48: u32_at(buf, 0x48),
        title: buf[TITLE_OFF..end].to_vec(),
    })
}
