#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct SeqRect {
    pub(super) x0: u32,
    pub(super) y0: u32,
    pub(super) x1: u32,
    pub(super) y1: u32,
}

impl SeqRect {
    pub(super) fn area(&self) -> u64 {
        u64::from(self.x1.saturating_sub(self.x0)) * u64::from(self.y1.saturating_sub(self.y0))
    }

    pub(super) fn minus_into(&self, hole: SeqRect, out: &mut Vec<SeqRect>) {
        let ix0 = self.x0.max(hole.x0);
        let iy0 = self.y0.max(hole.y0);
        let ix1 = self.x1.min(hole.x1);
        let iy1 = self.y1.min(hole.y1);
        if ix1 <= ix0 || iy1 <= iy0 {
            out.push(*self);
            return;
        }
        if self.y0 < iy0 {
            out.push(SeqRect {
                x0: self.x0,
                x1: self.x1,
                y0: self.y0,
                y1: iy0,
            });
        }
        if iy1 < self.y1 {
            out.push(SeqRect {
                x0: self.x0,
                x1: self.x1,
                y0: iy1,
                y1: self.y1,
            });
        }
        if self.x0 < ix0 {
            out.push(SeqRect {
                x0: self.x0,
                x1: ix0,
                y0: iy0,
                y1: iy1,
            });
        }
        if ix1 < self.x1 {
            out.push(SeqRect {
                x0: ix1,
                x1: self.x1,
                y0: iy0,
                y1: iy1,
            });
        }
    }
}

pub(super) fn seq_diff(rect: SeqRect, covered: &[SeqRect]) -> Vec<SeqRect> {
    if covered.is_empty() {
        return vec![rect];
    }
    let mut pieces = vec![rect];
    let mut spare: Vec<SeqRect> = Vec::new();
    for c in covered {
        spare.clear();
        for p in &pieces {
            p.minus_into(*c, &mut spare);
        }
        std::mem::swap(&mut pieces, &mut spare);
    }
    pieces
}

pub(super) fn seq_valid_after_write(prev_valid_on_out: &[SeqRect], written: SeqRect) -> Vec<SeqRect> {
    let mut out = Vec::with_capacity(prev_valid_on_out.len() * 4 + 1);
    for r in prev_valid_on_out {
        r.minus_into(written, &mut out);
    }
    out.push(written);
    out
}
