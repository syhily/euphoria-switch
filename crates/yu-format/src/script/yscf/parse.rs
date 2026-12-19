use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::truncated;
use crate::container::u16_at;
use crate::container::u32_at;
use crate::script::yscf::Yscf;
use crate::script::yscf::YscfLayout;
use crate::script::yscf::limit;

pub(super) fn parse_with_layout(
    buf: &[u8],
    origin: &[u8],
    version: u32,
    layout: YscfLayout,
    lenient: bool,
) -> Result<Yscf, Diag> {
    let title_len_off = layout.title_len_off();
    let title_off = layout.title_off();
    if buf.len() < title_off {
        return Err(truncated(origin, title_off, buf.len(), "YSCF header"));
    }
    let width = u32_at(buf, layout.width_off());
    let height = u32_at(buf, layout.height_off());
    let flag_28 = match layout {
        YscfLayout::V255 => 0,
        _ => u32_at(buf, 0x28),
    };
    let declared_title_len = usize::from(u16_at(buf, title_len_off));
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
        let bad_width = width.wrapping_sub(0x80) > 0x1f80;
        let bad_height = height.wrapping_sub(0x10) > 0x1ff0;
        check(
            bad_width,
            layout.width_off() as u64,
            format!("screen width {width:#x} outside 0x80..=0x2000 (unsigned engine check)"),
        )?;
        check(
            bad_height,
            layout.height_off() as u64,
            format!("screen height {height:#x} outside 0x10..=0x2000 (unsigned engine check)"),
        )?;
    }
    check(flag_28 > 1, 0x28, format!("switch +0x28 = {flag_28}; only 0/1 allowed"))?;
    if !lenient {
        check(
            declared_title_len > 0x80,
            title_len_off as u64,
            format!("title length {declared_title_len} exceeds 0x80"),
        )?;
    }
    let title_len = if lenient {
        declared_title_len.min(buf.len().saturating_sub(title_off))
    } else {
        declared_title_len
    };
    let end = title_off
        .checked_add(title_len)
        .ok_or_else(|| limit(origin, title_off as u64, "YSCF title length"))?;
    if end > buf.len() {
        return Err(truncated(origin, end, buf.len(), "YSCF title"));
    }
    if !lenient && buf[end..].iter().any(|&b| b != 0) {
        return Err(Diag::fatal(code::YSCF_FIELD, Boundary::Format)
            .at_data(origin, end as u64)
            .with_detail(format!(
                "{} layout still has {} non-zero trailing bytes after the title",
                layout.as_str(),
                buf.len() - end
            )));
    }

    let (file_priority_raw, switches, unknown_34, unknown_48, flag_18) = match layout {
        YscfLayout::New | YscfLayout::V500 => (
            [
                u32_at(buf, 0x2c),
                u32_at(buf, 0x30),
                u32_at(buf, 0x34),
                u32_at(buf, 0x38),
                u32_at(buf, 0x3c),
                u32_at(buf, 0x40),
                u32_at(buf, 0x44),
            ],
            buf[0x2c..0x34].try_into().unwrap(),
            buf[0x34..0x48].try_into().unwrap(),
            u32_at(buf, 0x48),
            u32_at(buf, 0x18),
        ),
        YscfLayout::Old => {
            let mut unknown = [0u8; 0x14];
            unknown[..0x0c].copy_from_slice(&buf[0x34..0x40]);
            ([0u32; 7], [0u8; 8], unknown, 0, u32_at(buf, 0x18))
        }
        YscfLayout::V292 | YscfLayout::V263 => (
            [
                u32_at(buf, 0x2c),
                u32_at(buf, 0x30),
                u32_at(buf, 0x34),
                u32_at(buf, 0x38),
                0,
                0,
                0,
            ],
            [0u8; 8],
            [0u8; 0x14],
            0,
            0,
        ),
        YscfLayout::V255 => ([0u32; 7], [0u8; 8], [0u8; 0x14], 0, 0),
    };

    let (image_ext_order, sound_ext_order) = if layout.has_image_ext_order() {
        (buf[0x1c..0x24].try_into().unwrap(), buf[0x24..0x28].try_into().unwrap())
    } else {
        ([0u8; 8], [0u8; 4])
    };

    Ok(Yscf {
        version,
        layout,
        width,
        height,
        flag_18,
        image_ext_order,
        sound_ext_order,
        flag_28,
        switches,
        file_priority_raw,
        unknown_34,
        unknown_48,
        title: buf[title_off..end].to_vec(),
    })
}
