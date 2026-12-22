mod input;
mod op;
mod sources;

use std::collections::BTreeMap;

use crate::matrix::Step;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::CellDraw;
use crate::matrix::Step::ColdCellCopy;
use crate::matrix::Step::ColdFullCopy;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::Picture;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenCopyRegion;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Swap;
use crate::matrix::campaign::OpName;

#[derive(Default)]
pub(super) struct Stats {
    pub sequences: u64,
    pub commands: u64,
    pub frames: u64,
    pub(super) pairs: BTreeMap<[OpName; 2], u64>,
    pub(super) triples: BTreeMap<[OpName; 3], u64>,
    pub states: BTreeMap<(OpName, u8, u8, bool), u64>,
    pub consumers: BTreeMap<(OpName, OpName), u64>,
}

impl Stats {
    pub(super) fn missing_consumers(&self) -> Option<String> {
        for preceding in ["FRAME", "RECTPAINT"] {
            for copy in ["SCREEN_COPY", "SCREEN_COPY2"] {
                if !self.pairs.contains_key(&[preceding, copy]) {
                    return Some(format!("missing screen capture: {preceding} → {copy}"));
                }
            }
        }
        for (source, op) in [
            ("TEXT", "TEXT"),
            ("ASSET", "TEXT"),
            ("CROP", "TEXT"),
            ("BITMAP", "TEXT"),
            ("TEXT", "BITMAP"),
            ("TEXT", "ALPHA_CELL_MERGE"),
            ("TEXT", "ALPHA_CELL_MERGE2"),
            ("ALPHA_CELL_TEXT", "TEXT"),
            ("BITMAP", "BITMAP"),
            ("BITMAP", "RECTPAINT3"),
            ("COLD_BITMAP", "BITMAP"),
            ("COLD_CELL", "MEIDO"),
            ("COLD_TINTED_CELL", "SIZE"),
            ("COLD_TINTED_CELL", "SIZE2"),
            ("COLD_SCALED_CELL", "CELL_MERGE"),
            ("COLD_SCALED_CELL", "CELL_MERGE2"),
            ("TINTED_CELL", "SIZE"),
            ("TINTED_CELL", "SIZE2"),
            ("SCALED_CELL", "CELL_MERGE"),
            ("SCALED_CELL", "CELL_MERGE2"),
        ] {
            if !self.consumers.contains_key(&(source, op)) {
                return Some(format!("missing source consumer: {source} → {op}"));
            }
        }
        for source in [
            "GROUP",
            "PICTURE_GROUP",
            "FROZEN_GROUP",
            "PICTURE_SCREEN",
            "FROZEN_SCREEN",
            "CROP_GROUP",
            "CROP_SCREEN",
            "CELL_GROUP",
            "CELL_SCREEN",
            "CROP_FILL_SCREEN",
            "NESTED_GROUP",
            "NESTED_SCREEN",
            "ALPHA_GROUP",
            "ALPHA_SCREEN",
            "ALPHA_FILL",
            "ALPHA_PICTURE",
            "BLEND_GROUP",
            "BLEND_SCREEN",
            "AFFINE_GROUP",
            "AFFINE_SCREEN",
            "SCALE_GROUP",
            "SCALE_SCREEN",
            "TEXT",
            "TEXT_GROUP",
            "TEXT_SCREEN",
            "BITMAP_TEXT_GROUP",
            "BITMAP_TEXT_SCREEN",
            "TRANSITION_GROUP",
            "TRANSITION_SCREEN",
            "GROUP_TRANSITION_GROUP",
            "GROUP_TRANSITION_SCREEN",
            "REGION_SCREEN",
            "SCREEN",
            "BITMAP",
            "COLD_BITMAP",
            "CELL_BITMAP",
            "COLD_CELL_BITMAP",
            "ALPHA_CELL_TEXT",
        ] {
            for op in [
                "COPY",
                "COPY2",
                "MERGE",
                "MERGE2",
                "HORIZONTAL",
                "VERTICAL",
                "REVERSE",
                "MID",
                "SIZE",
                "SIZE2",
            ] {
                if !self.consumers.contains_key(&(source, op)) {
                    return Some(format!("missing source consumer: {source} → {op}"));
                }
            }
        }
        None
    }

    pub(super) fn record(&mut self, steps: &[Step]) {
        self.sequences += 1;
        let mut live = [false; 4];
        let mut visible = [true; 4];
        let mut alpha = [256; 4];
        let mut pending_alpha = [0; 4];
        let mut pending_alpha_dirty = [false; 4];
        let mut sources = [None; 4];
        let mut bitmap = None;
        let mut group_picture = None;
        let mut screen_picture = None;
        let mut rendered = false;
        let (mut prev, mut prev2) = (None, None);
        for &step in steps {
            if matches!(step, GroupCopy(..) | ScreenCopy(_) | ScreenCopyRegion(..) | Render) {
                for i in 0..4 {
                    if pending_alpha_dirty[i] {
                        alpha[i] = pending_alpha[i];
                        pending_alpha_dirty[i] = false;
                    }
                }
            }
            match step {
                Alpha(i, a) => {
                    pending_alpha[i] = a.clamp(0, 256);
                    pending_alpha_dirty[i] = true;
                }
                Create(i) | Canvas(i, _) | End(i) => {
                    alpha[i] = 256;
                    pending_alpha[i] = 0;
                    pending_alpha_dirty[i] = false;
                }
                Copy(src, dst, true, _) => {
                    alpha[dst] = alpha[src];
                    pending_alpha[dst] = pending_alpha[src];
                    pending_alpha_dirty[dst] = pending_alpha_dirty[src];
                }
                ColdCellCopy(i, true, _) | ColdFullCopy(i, true) | GroupCopy(i, true, _) => alpha[i] = 256,
                ScreenTile(..) | Picture { screen: true, .. } => alpha[1] = 256,
                ScreenCopy(_) | ScreenCopyRegion(..) => alpha[3] = 256,
                Swap(a, b) => {
                    alpha.swap(a, b);
                    pending_alpha.swap(a, b);
                    pending_alpha_dirty.swap(a, b);
                }
                _ => {}
            }
            let op = op::classify_op(step, &alpha, &mut live, &mut visible, &mut rendered, &mut self.frames);
            let input = input::input_source(step, &sources);
            if let CellDraw(_, dst, ..) = step
                && let Some(base) = sources[dst]
            {
                *self.consumers.entry((base, op)).or_default() += 1;
            }
            if let Some(source) = input {
                *self.consumers.entry((source, op)).or_default() += 1;
            }
            sources::track_sources(
                step,
                &alpha,
                op,
                &mut sources,
                &mut bitmap,
                &mut group_picture,
                &mut screen_picture,
            );
            self.commands += u64::from(!matches!(step, Render));
            if let Some(a) = prev {
                *self.pairs.entry([a, op]).or_default() += 1;
                if let Some(b) = prev2 {
                    *self.triples.entry([b, a, op]).or_default() += 1;
                }
            }
            prev2 = prev;
            prev = Some(op);
        }
    }
}
