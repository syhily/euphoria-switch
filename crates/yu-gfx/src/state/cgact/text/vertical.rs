pub(super) struct VerticalNudge {
    pub dx: i64,
    pub dy: i64,
}

pub(super) fn vertical_nudge(bytes: &[u8]) -> Option<VerticalNudge> {
    let (dx, dy) = match bytes {
        // cp932 「 」 『 』 【 】: es.TX.XYCHOSEI.CHK nudges these toward where its rotated glyphs
        // belong; the font's vertical forms are already placed, so the nudge is undone.
        [0x81, 0x75] => (-5, 5),
        [0x81, 0x76] => (5, -10),
        [0x81, 0x77] => (-5, 15),
        [0x81, 0x78] => (5, -15),
        [0x81, 0x79] => (0, -10),
        [0x81, 0x7a] => (0, -10),
        // cp932 、 。 ， ．: the same nudge moves the horizontal marks to the top-right corner.
        [0x81, 0x41] | [0x81, 0x42] | [0x81, 0x43] | [0x81, 0x44] => (-60, 50),
        _ => return None,
    };
    Some(VerticalNudge { dx, dy })
}
