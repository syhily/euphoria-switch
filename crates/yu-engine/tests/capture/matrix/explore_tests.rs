use std::collections::BTreeMap;

use super::campaign::OpName;
use super::campaign::run;
use super::*;

#[derive(Default)]
pub struct Stats {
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
            let op = match step {
                Picture { screen, .. } => {
                    if screen {
                        live[1] = true;
                        visible[1] = true;
                        "SCREEN_PICTURE"
                    } else {
                        "GROUP_PICTURE"
                    }
                }
                NestedImage(..) => "NESTED_IMAGE",
                PlaceGroup(..) => "PLACE_GROUP",
                AffinePicture(..) => "AFFINE",
                GroupAlpha(..) => "GROUP_ALPHA",
                Mode(..) => "MODE",
                DropNested => "NESTED_END",
                FreezePicture(_, None) => "FREEZE_PICTURE",
                FreezePicture(_, Some(_)) => "CROP_PICTURE",
                ShowPicture(screen, show) => {
                    if screen {
                        visible[1] = show;
                    }
                    "SHOW_PICTURE"
                }
                TintPicture(..) => "TINT_PICTURE",
                ScreenTile(..) => {
                    live[1] = true;
                    visible[1] = true;
                    "SCREEN_TILE"
                }
                ScreenCopyRegion(attrs, _) => {
                    live[3] = true;
                    visible[3] = true;
                    if attrs { "SCREEN_COPY" } else { "SCREEN_COPY2" }
                }
                ScreenCopy(attrs) => {
                    live[3] = true;
                    visible[3] = true;
                    if attrs { "SCREEN_COPY" } else { "SCREEN_COPY2" }
                }
                Child(..) => "GROUP_CHILD",
                Tint(..) => "GROUP_PAINT",
                DropGroup => "GROUP_END",
                GroupCopy(i, attrs, _) => {
                    if attrs || !live[i] {
                        visible[i] = true;
                    }
                    live[i] = true;
                    if attrs { "GROUP_COPY" } else { "GROUP_COPY2" }
                }
                ColdBitmapAtlas(_) => "COLD_BITMAP_ATLAS",
                ColdFullCopy(i, attrs) => {
                    live[i] = true;
                    if attrs { "COLD_COPY" } else { "COLD_COPY2" }
                }
                ColdCellCopy(i, attrs, _) => {
                    visible[i] = !attrs && (!live[i] || visible[i]);
                    live[i] = true;
                    if attrs { "COLD_CELL_COPY" } else { "COLD_CELL_COPY2" }
                }
                BitmapAtlas(_) => "BITMAP_ATLAS",
                BitmapTint(_) | CellTint(..) => "MEIDO",
                CellDraw(src, dst, second, ..) if alpha[src] < 256 || alpha[dst] < 256 => {
                    if second {
                        "ALPHA_CELL_MERGE2"
                    } else {
                        "ALPHA_CELL_MERGE"
                    }
                }
                CellDraw(_, _, second, ..) => {
                    if second {
                        "CELL_MERGE2"
                    } else {
                        "CELL_MERGE"
                    }
                }
                BitmapDraw(..) => "BITMAP",
                BitmapEnd => "BITMAP_END",
                Text(..) => "TEXT",
                PageClear(..) => "PAGE_CLEAR",
                GroupText(..) => "GROUP_TEXT",
                GroupBitmap => "GROUP_BITMAP",
                TransitionMask(..) => "TRANSITION_MASK",
                Transition(..) => "TRANSITION",
                GroupTransition(..) => "GROUP_TRANSITION",
                Create(i) | Canvas(i, _) => {
                    live[i] = true;
                    visible[i] = true;
                    if matches!(step, Create(_)) { "CG" } else { "CANVAS" }
                }
                End(i) => {
                    live[i] = false;
                    "CGEND"
                }
                Show(i, v) => {
                    visible[i] = v;
                    if v { "SHOW" } else { "HIDE" }
                }
                Copy(a, b, attrs, _) => {
                    if attrs {
                        visible[b] = visible[a];
                    } else if !live[b] {
                        visible[b] = true;
                    }
                    live[b] = true;
                    if attrs { "COPY" } else { "COPY2" }
                }
                Alpha(..) => "ALPHA",
                Mask(..) => "MID",
                Merge(_, _, second, ..) => {
                    if second {
                        "MERGE2"
                    } else {
                        "MERGE"
                    }
                }
                Swap(a, b) => {
                    visible.swap(a, b);
                    "SWAP2"
                }
                ScaleTo(_, dst, _, linear, _) => {
                    if !live[dst] {
                        visible[dst] = true;
                    }
                    live[dst] = true;
                    if linear { "SIZE2_TO" } else { "SIZE_TO" }
                }
                Rotate(..) => "ROTATION",
                Scale4(..) => "SIZE4",
                Scale(_, _, linear, _) => {
                    if linear {
                        "SIZE2"
                    } else {
                        "SIZE"
                    }
                }
                Priority(_, 0) => "SIZE",
                Priority(_, 1) => "REVERSE",
                Priority(..) => "UNKNOWN",
                Modify(_, change) => match change {
                    H => "HORIZONTAL",
                    V => "VERTICAL",
                    Invert => "REVERSE",
                    Paint(mode, ..) => ["RECTPAINT", "RECTPAINT2", "RECTPAINT3"][mode as usize - 1],
                },
                Render => {
                    rendered = true;
                    self.frames += 1;
                    "FRAME"
                }
            };
            let input = match step {
                Text(src, ..)
                | BitmapDraw(src, ..)
                | CellDraw(src, ..)
                | CellTint(src, _)
                | Copy(src, ..)
                | Modify(src, _)
                | Priority(src, ..)
                | Rotate(src, ..)
                | Scale(src, ..)
                | Scale4(src, ..)
                | ScaleTo(src, ..)
                | Merge(src, ..)
                | Mask(src, _) => sources[src],
                _ => None,
            };
            if let CellDraw(_, dst, ..) = step {
                if let Some(base) = sources[dst] {
                    *self.consumers.entry((base, op)).or_default() += 1;
                }
            }
            if let Some(source) = input {
                *self.consumers.entry((source, op)).or_default() += 1;
            }
            match step {
                Picture { screen: true, .. } => {
                    screen_picture = Some("PICTURE_SCREEN");
                    sources[1] = None;
                }
                GroupTransition(true, ..) => screen_picture = Some("GROUP_TRANSITION_SCREEN"),
                GroupTransition(false, ..) => group_picture = Some("GROUP_TRANSITION_GROUP"),
                Transition(true, ..) => screen_picture = Some("TRANSITION_SCREEN"),
                Transition(false, ..) => group_picture = Some("TRANSITION_GROUP"),
                Mode(true, _) => screen_picture = Some("BLEND_SCREEN"),
                Mode(false, 0) => group_picture = Some("ALPHA_GROUP"),
                Mode(false, _) => group_picture = Some("BLEND_GROUP"),
                AffinePicture(false, x, y) if x.abs() > 1 || y.abs() > 1 => group_picture = Some("SCALE_GROUP"),
                AffinePicture(true, x, y) if x.abs() > 1 || y.abs() > 1 => screen_picture = Some("SCALE_SCREEN"),
                AffinePicture(false, ..) => group_picture = Some("AFFINE_GROUP"),
                AffinePicture(true, ..) => screen_picture = Some("AFFINE_SCREEN"),
                GroupAlpha(false, _) => group_picture = Some("ALPHA_GROUP"),
                GroupAlpha(true, _) => screen_picture = Some("ALPHA_SCREEN"),
                PlaceGroup(false, ..) => group_picture = Some("NESTED_GROUP"),
                PlaceGroup(true, ..) => screen_picture = Some("NESTED_SCREEN"),
                DropNested => screen_picture = None,
                Picture { screen: false, .. } => group_picture = Some("PICTURE_GROUP"),
                FreezePicture(true, None) => screen_picture = Some("FROZEN_SCREEN"),
                FreezePicture(false, None) => group_picture = Some("FROZEN_GROUP"),
                FreezePicture(true, Some(_)) => screen_picture = Some("CROP_SCREEN"),
                FreezePicture(false, Some(_)) => group_picture = Some("CROP_GROUP"),
                TintPicture(true, _) => screen_picture = Some("CELL_SCREEN"),
                TintPicture(false, _) => group_picture = Some("CELL_GROUP"),
                DropGroup | Tint(1, _) => group_picture = None,
                ScreenTile(..) => {
                    screen_picture = None;
                    sources[1] = None;
                }
                ScreenCopy(_) if alpha[1] < 255 && screen_picture == Some("PICTURE_SCREEN") => {
                    sources[3] = Some("ALPHA_PICTURE")
                }
                ScreenCopy(_) if alpha[1] < 255 && screen_picture.is_none() => sources[3] = Some("ALPHA_FILL"),
                ScreenCopy(_) if sources[1] == Some("CROP") && screen_picture.is_none() => {
                    sources[3] = Some("CROP_FILL_SCREEN")
                }
                ScreenCopyRegion(..) => sources[3] = Some("REGION_SCREEN"),
                ScreenCopy(_) => sources[3] = Some(screen_picture.unwrap_or("SCREEN")),
                GroupCopy(i, ..) => sources[i] = Some(group_picture.unwrap_or("GROUP")),
                Text(1, ..) => {
                    screen_picture = Some("TEXT_SCREEN");
                    sources[1] = Some("TEXT");
                }
                GroupText(..) => group_picture = Some("TEXT_GROUP"),
                GroupBitmap => group_picture = Some("BITMAP_TEXT_GROUP"),
                BitmapDraw(1, ..) => {
                    screen_picture = Some("BITMAP_TEXT_SCREEN");
                    sources[1] = bitmap;
                }
                Text(i, ..) => sources[i] = Some("TEXT"),
                BitmapAtlas(_) => bitmap = Some("BITMAP"),
                ColdBitmapAtlas(_) => bitmap = Some("COLD_BITMAP"),
                BitmapEnd => bitmap = None,
                BitmapDraw(i, ..) => sources[i] = bitmap,
                ColdCellCopy(i, ..) | ColdFullCopy(i, ..) => sources[i] = Some("COLD_CELL"),
                CellTint(i, _) if sources[i] == Some("COLD_CELL") => sources[i] = Some("COLD_TINTED_CELL"),
                Scale(i, ..) if sources[i] == Some("COLD_TINTED_CELL") => sources[i] = Some("COLD_SCALED_CELL"),
                CellDraw(_, i, ..)
                    if sources[i] == Some("TEXT") && matches!(op, "ALPHA_CELL_MERGE" | "ALPHA_CELL_MERGE2") =>
                {
                    sources[i] = Some("ALPHA_CELL_TEXT")
                }
                CellDraw(src, i, ..) if sources[src] == Some("COLD_SCALED_CELL") => {
                    sources[i] = Some("COLD_CELL_BITMAP")
                }
                CellTint(i, _) => sources[i] = Some("TINTED_CELL"),
                Scale(i, ..) if matches!(sources[i], Some("TINTED_CELL" | "SCALED_CELL")) => {
                    sources[i] = Some("SCALED_CELL")
                }
                CellDraw(_, i, ..) => sources[i] = Some("CELL_BITMAP"),
                Swap(a, b) => sources.swap(a, b),
                Create(i) => sources[i] = Some("ASSET"),
                Copy(_, i, _, Some(_)) => sources[i] = Some("CROP"),
                Canvas(i, _)
                | End(i)
                | PageClear(i)
                | Copy(_, i, ..)
                | ScaleTo(_, i, ..)
                | Scale(i, ..)
                | Scale4(i, ..)
                | Modify(i, _)
                | Priority(i, ..)
                | Rotate(i, ..)
                | Merge(_, i, ..)
                | Mask(_, i) => sources[i] = None,
                _ => {}
            }
            self.commands += u64::from(!matches!(step, Render));
            let mut layers = 0u8;
            let mut shown = 0u8;
            for i in 0..4 {
                layers |= u8::from(live[i]) << i;
                shown |= u8::from(live[i] && visible[i]) << i;
            }
            *self.states.entry((op, layers, shown, rendered)).or_default() += 1;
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

pub(super) fn git(args: &[&str]) -> String {
    std::process::Command::new("git")
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".into())
}

#[test]
#[ignore = "explicitly select quick, incremental, deep or release with YU_MATRIX_TIER"]
fn explore() {
    if let Ok(tier) = std::env::var("YU_MATRIX_TIER") {
        run(&tier);
    } else {
        run("quick");
    }
}
