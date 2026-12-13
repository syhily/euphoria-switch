use crate::code;
use crate::container::{read_header, truncated, u16_at, u32_at};
use yu_log::{Boundary, Diag};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YscfLayout {
    New,

    Old,

    V292,

    V263,

    V255,

    V500,
}

impl YscfLayout {
    const ALL: [YscfLayout; 6] = [
        YscfLayout::New,
        YscfLayout::Old,
        YscfLayout::V292,
        YscfLayout::V263,
        YscfLayout::V255,
        YscfLayout::V500,
    ];

    fn width_off(self) -> usize {
        match self {
            YscfLayout::New | YscfLayout::Old | YscfLayout::V500 => 0x10,
            YscfLayout::V292 | YscfLayout::V263 | YscfLayout::V255 => 0x14,
        }
    }

    fn height_off(self) -> usize {
        self.width_off() + 4
    }

    fn title_len_off(self) -> usize {
        match self {
            YscfLayout::New => 0x4c,
            YscfLayout::Old | YscfLayout::V292 => 0x40,
            YscfLayout::V263 => 0x3c,
            YscfLayout::V255 => 0x30,
            YscfLayout::V500 => 0x58,
        }
    }

    fn title_off(self) -> usize {
        self.title_len_off() + 2
    }

    #[must_use]
    pub fn has_image_ext_order(self) -> bool {
        !matches!(self, YscfLayout::V255)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            YscfLayout::New => "new",
            YscfLayout::Old => "old",
            YscfLayout::V292 => "v292",
            YscfLayout::V263 => "v263",
            YscfLayout::V255 => "v255",
            YscfLayout::V500 => "v500",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Yscf {
    pub version: u32,

    pub layout: YscfLayout,

    pub width: u32,

    pub height: u32,

    pub flag_18: u32,

    pub image_ext_order: [u8; 8],

    pub sound_ext_order: [u8; 4],

    pub flag_28: u32,

    pub switches: [u8; 8],

    pub file_priority_raw: [u32; 7],

    pub unknown_34: [u8; 0x14],

    pub unknown_48: u32,

    pub title: Vec<u8>,
}

impl Yscf {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        Self::parse_impl(buf, origin, false)
    }

    pub fn parse_lenient(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        Self::parse_impl(buf, origin, true)
    }

    fn parse_impl(buf: &[u8], origin: &[u8], lenient: bool) -> Result<Self, Diag> {
        let header = read_header(buf, origin, b"YSCF")?;
        let mut accepted: Vec<Yscf> = Vec::new();
        let mut first_error: Option<Diag> = None;
        for layout in YscfLayout::ALL {
            if layout == YscfLayout::V500 && header.version < 0x1f4 {
                continue;
            }

            match parse_with_layout(buf, origin, header.version, layout, lenient) {
                Ok(y) => accepted.push(y),
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        if lenient && accepted.len() > 1 {
            let non_empty: Vec<Yscf> = accepted
                .iter()
                .filter(|y| !y.title.is_empty())
                .cloned()
                .collect();
            if non_empty.len() == 1 {
                return Ok(non_empty.into_iter().next().expect("length 1"));
            }
        }
        match accepted.len() {
            1 => Ok(accepted.pop().expect("length 1")),
            0 => Err(first_error.unwrap_or_else(|| {
                Diag::fatal(code::YSCF_FIELD, Boundary::Format)
                    .at_data(origin, 0x10)
                    .with_detail("no structurally consistent header layout for yscfg.ybn")
            })),
            _ => {
                let names: Vec<&str> = accepted.iter().map(|y| y.layout.as_str()).collect();
                Err(Diag::fatal(code::YSCF_FIELD, Boundary::Format)
                    .at_data(origin, 0x10)
                    .with_detail(format!(
                        "multiple layouts close for yscfg.ybn ({}); no unique verdict",
                        names.join("/")
                    )))
            }
        }
    }
}

fn parse_with_layout(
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
    check(
        flag_28 > 1,
        0x28,
        format!("switch +0x28 = {flag_28}; only 0/1 allowed"),
    )?;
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
        (
            buf[0x1c..0x24].try_into().unwrap(),
            buf[0x24..0x28].try_into().unwrap(),
        )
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

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(len: usize) -> Vec<u8> {
        let mut buf = vec![0u8; len];
        buf[..4].copy_from_slice(b"YSCF");
        buf[4..8].copy_from_slice(&474u32.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&1280u32.to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&720u32.to_le_bytes());
        buf[0x18..0x1c].copy_from_slice(&1u32.to_le_bytes());
        buf[0x28..0x2c].copy_from_slice(&0u32.to_le_bytes());

        buf[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());

        buf[0x34..0x38].copy_from_slice(&1u32.to_le_bytes());

        buf[0x38..0x3c].copy_from_slice(&1u32.to_le_bytes());

        buf
    }

    #[test]
    fn old_layout_uses_0x40_caption() {
        let title = b"old-title";
        let mut buf = base(0x42 + title.len());
        buf[0x40..0x42].copy_from_slice(&(title.len() as u16).to_le_bytes());
        buf[0x42..].copy_from_slice(title);

        let cfg = Yscf::parse(&buf, b"v474/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::Old);
        assert_eq!((cfg.width, cfg.height), (1280, 720));
        assert_eq!(cfg.title, title);
        assert_eq!(cfg.file_priority_raw, [0u32; 7]);
    }

    #[test]
    fn old_title_zero_padding_does_not_make_v500_close() {
        let mut buf = base(0x5a);
        buf[0x40..0x42].copy_from_slice(&24u16.to_le_bytes());
        buf[0x42..0x4f].copy_from_slice(b"\xb1\xb3\xb5\xc2Sensation");

        let cfg = Yscf::parse(&buf, b"v474/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::Old);
        assert_eq!(cfg.title.len(), 24);
        assert_eq!(&cfg.title[..13], b"\xb1\xb3\xb5\xc2Sensation");
    }

    #[test]
    fn new_layout_uses_0x4c_caption() {
        let title = b"new-title";
        let mut buf = base(0x4e + title.len());
        buf[0x4c..0x4e].copy_from_slice(&(title.len() as u16).to_le_bytes());
        buf[0x4e..].copy_from_slice(title);

        let cfg = Yscf::parse(&buf, b"v495/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::New);
        assert_eq!(cfg.title, title);
    }

    #[test]
    fn lenient_clamps_oversized_title_to_file_tail() {
        let title = b"\xb9\xe2\xd2\xed\xd5\xbd\xbc\xa7 ExS-TiA finale";
        let mut buf = base(0x4e + title.len());
        buf[0x4c..0x4e].copy_from_slice(&0x00ffu16.to_le_bytes());
        buf[0x4e..].copy_from_slice(title);

        let err = Yscf::parse(&buf, b"repack/yscfg.ybn").unwrap_err();
        assert!(
            err.to_string().contains("title length 255 exceeds 0x80"),
            "strict mode must still reject: {err}"
        );

        let cfg = Yscf::parse_lenient(&buf, b"repack/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::New);
        assert_eq!(cfg.title, title);
        assert_eq!((cfg.width, cfg.height), (1280, 720));
    }

    #[test]
    fn lenient_ignores_tail_junk_and_picks_titled_layout() {
        let title = b"REPACKED";
        let junk = b"JUNK\x01";
        let mut buf = base(0x4e + title.len() + junk.len());
        buf[0x4c..0x4e].copy_from_slice(&(title.len() as u16).to_le_bytes());
        buf[0x4e..0x4e + title.len()].copy_from_slice(title);
        buf[0x4e + title.len()..].copy_from_slice(junk);

        assert!(
            Yscf::parse(&buf, b"repack-tail/yscfg.ybn").is_err(),
            "strict mode must still require zero trailing bytes"
        );
        let cfg = Yscf::parse_lenient(&buf, b"repack-tail/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::New);
        assert_eq!(cfg.title, title);
    }

    #[test]
    fn v500_layout_uses_0x58_caption() {
        let title = b"SampleTitle";
        let mut buf = base(0x5a + title.len());
        buf[4..8].copy_from_slice(&500u32.to_le_bytes());

        buf[0x58..0x5a].copy_from_slice(&(title.len() as u16).to_le_bytes());
        buf[0x5a..].copy_from_slice(title);

        let cfg = Yscf::parse(&buf, b"v500/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::V500);
        assert_eq!((cfg.width, cfg.height), (1280, 720));
        assert_eq!(cfg.title, title);
    }

    #[test]
    fn v255_layout_uses_0x30_caption() {
        let title = b"ERIS Ver0.55";
        let mut buf = vec![0u8; 0x32 + title.len()];
        buf[..4].copy_from_slice(b"YSCF");
        buf[4..8].copy_from_slice(&255u32.to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&800u32.to_le_bytes());
        buf[0x18..0x1c].copy_from_slice(&600u32.to_le_bytes());
        buf[0x24..0x28].copy_from_slice(&1u32.to_le_bytes());
        buf[0x30..0x32].copy_from_slice(&(title.len() as u16).to_le_bytes());
        buf[0x32..].copy_from_slice(title);

        let cfg = Yscf::parse(&buf, b"v255/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::V255);
        assert_eq!((cfg.width, cfg.height), (800, 600));
        assert_eq!(cfg.title, title);
        assert!(!cfg.layout.has_image_ext_order());
    }

    #[test]
    fn v292_layout_reads_engine_fields() {
        let title = b"ERIS Ver0.92";
        let mut buf = vec![0u8; 0x42 + title.len()];
        buf[..4].copy_from_slice(b"YSCF");
        buf[4..8].copy_from_slice(&292u32.to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&800u32.to_le_bytes());
        buf[0x18..0x1c].copy_from_slice(&600u32.to_le_bytes());
        buf[0x1c..0x24].copy_from_slice(&[1, 2, 3, 4, 5, 0, 0, 0]);
        buf[0x24..0x28].copy_from_slice(&[1, 2, 0, 0]);
        buf[0x2c..0x30].copy_from_slice(&1u32.to_le_bytes());
        buf[0x40..0x42].copy_from_slice(&(title.len() as u16).to_le_bytes());
        buf[0x42..].copy_from_slice(title);

        let cfg = Yscf::parse(&buf, b"v292/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::V292);
        assert_eq!((cfg.width, cfg.height), (800, 600));
        assert_eq!(cfg.image_ext_order, [1, 2, 3, 4, 5, 0, 0, 0]);
        assert_eq!(cfg.sound_ext_order, [1, 2, 0, 0]);
        assert_eq!(cfg.file_priority_raw[0], 1);
        assert_eq!(cfg.title, title);
    }

    #[test]
    fn v263_layout_uses_0x3c_caption() {
        let title = b"TestGame";
        let mut buf = vec![0u8; 0x3e + title.len()];
        buf[..4].copy_from_slice(b"YSCF");
        buf[4..8].copy_from_slice(&263u32.to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&800u32.to_le_bytes());
        buf[0x18..0x1c].copy_from_slice(&600u32.to_le_bytes());
        buf[0x1c..0x24].copy_from_slice(&[1, 2, 3, 4, 5, 0, 0, 0]);
        buf[0x24..0x28].copy_from_slice(&[1, 2, 0, 0]);
        buf[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());
        buf[0x3c..0x3e].copy_from_slice(&(title.len() as u16).to_le_bytes());
        buf[0x3e..].copy_from_slice(title);

        let cfg = Yscf::parse(&buf, b"v263/yscfg.ybn").unwrap();
        assert_eq!(cfg.layout, YscfLayout::V263);
        assert_eq!((cfg.width, cfg.height), (800, 600));
        assert_eq!(cfg.image_ext_order, [1, 2, 3, 4, 5, 0, 0, 0]);
        assert_eq!(cfg.sound_ext_order, [1, 2, 0, 0]);
        assert_eq!(cfg.title, title);
    }

    #[test]
    fn multiple_closing_layouts_are_rejected() {
        let mut buf = vec![0u8; 0x42];
        buf[..4].copy_from_slice(b"YSCF");
        buf[0x14..0x18].copy_from_slice(&800u32.to_le_bytes());
        buf[0x18..0x1c].copy_from_slice(&600u32.to_le_bytes());

        let error = Yscf::parse(&buf, b"ambiguous").unwrap_err();
        assert_eq!(error.code, code::YSCF_FIELD);
        assert!(
            error.detail.contains("multiple layouts"),
            "{}",
            error.detail
        );
    }
}
