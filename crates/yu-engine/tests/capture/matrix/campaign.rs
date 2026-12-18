use super::*;
use std::fs;
use std::ops::Range;
use std::path::Path;

const FIXED_END: u64 = 10_000;

fn reserve(root: &Path, count: u64) -> std::io::Result<Range<u64>> {
    use std::io::{Error, ErrorKind, Write};
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("reserve.lock"))?;
    lock.lock()?;
    let cursor = root.join("next-seed");
    let invalid = || Error::new(ErrorKind::InvalidData, "invalid matrix seed ledger");
    let start = match fs::read_to_string(&cursor) {
        Ok(text) => text.trim().parse::<u64>().map_err(|_| invalid())?,
        Err(err) if err.kind() == ErrorKind::NotFound => FIXED_END,
        Err(err) => return Err(err),
    };
    if start < FIXED_END || count == 0 {
        return Err(invalid());
    }
    let end = start.checked_add(count).ok_or_else(invalid)?;
    let temp = root.join("next-seed.tmp");
    let mut writer = fs::File::create(&temp)?;
    writeln!(writer, "{end}")?;
    writer.sync_all()?;
    drop(writer);
    fs::rename(temp, cursor)?;
    Ok(start..end)
}

#[test]
fn campaigns_never_reassign_reserved_seeds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../../target/matrix-reserve-test-{}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let first = reserve(&root, 50_000).unwrap();
    let mut ranges = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| reserve(&root, 1_000_000).unwrap()))
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    let last = reserve(&root, 10_000_000).unwrap();
    fs::remove_dir_all(root).unwrap();
    assert_eq!(first, 10_000..60_000);
    ranges.sort_by_key(|r| r.start);
    let mut end = first.end;
    for range in ranges {
        assert_eq!(range, end..end + 1_000_000);
        end = range.end;
    }
    assert_eq!(last, 4_060_000..14_060_000);
}

#[test]
fn records_ordered_operations_and_frame_boundaries() {
    let mut stats = Stats::default();
    stats.record(&[
        Create(0),
        Copy(0, 1, true, None),
        Modify(1, H),
        Render,
        End(0),
    ]);
    stats.record(&[Canvas(0, (3, 3)), Render]);
    assert_eq!((stats.sequences, stats.commands, stats.frames), (2, 5, 2));
    assert_eq!(stats.pairs.len(), 5);
    assert_eq!(stats.triples.len(), 3);
    assert_eq!(stats.triples[&["CG", "COPY", "HORIZONTAL"]], 1);
    assert_eq!(stats.triples[&["HORIZONTAL", "FRAME", "CGEND"]], 1);
}

#[test]
fn random_sources_reach_real_consumers() {
    let mut stats = Stats::default();
    let mut runner = Runner::new(false);
    for seed in 0..256 {
        check_seed(&mut runner, seed, &mut stats).unwrap();
    }
    assert_eq!(stats.missing_consumers(), None);
    stats.consumers.remove(&("GROUP", "COPY2"));
    assert!(stats.missing_consumers().is_some());
}

use std::collections::BTreeMap;
type OpName = &'static str;

#[derive(Default)]
pub(super) struct Stats {
    sequences: u64,
    commands: u64,
    frames: u64,
    pub(super) pairs: BTreeMap<[OpName; 2], u64>,
    pub(super) triples: BTreeMap<[OpName; 3], u64>,
    states: BTreeMap<(OpName, u8, u8, bool), u64>,
    consumers: BTreeMap<(OpName, OpName), u64>,
}

impl Stats {
    fn missing_consumers(&self) -> Option<String> {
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
            if matches!(
                step,
                GroupCopy(..) | ScreenCopy(_) | ScreenCopyRegion(..) | Render
            ) {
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
                ColdCellCopy(i, true, _) | ColdFullCopy(i, true) | GroupCopy(i, true, _) => {
                    alpha[i] = 256
                }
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
                    if attrs {
                        "SCREEN_COPY"
                    } else {
                        "SCREEN_COPY2"
                    }
                }
                ScreenCopy(attrs) => {
                    live[3] = true;
                    visible[3] = true;
                    if attrs {
                        "SCREEN_COPY"
                    } else {
                        "SCREEN_COPY2"
                    }
                }
                Child(..) => "GROUP_CHILD",
                Tint(..) => "GROUP_PAINT",
                DropGroup => "GROUP_END",
                GroupCopy(i, attrs, _) => {
                    if attrs || !live[i] {
                        visible[i] = true;
                    }
                    live[i] = true;
                    if attrs {
                        "GROUP_COPY"
                    } else {
                        "GROUP_COPY2"
                    }
                }
                ColdBitmapAtlas(_) => "COLD_BITMAP_ATLAS",
                ColdFullCopy(i, attrs) => {
                    live[i] = true;
                    if attrs {
                        "COLD_COPY"
                    } else {
                        "COLD_COPY2"
                    }
                }
                ColdCellCopy(i, attrs, _) => {
                    visible[i] = !attrs && (!live[i] || visible[i]);
                    live[i] = true;
                    if attrs {
                        "COLD_CELL_COPY"
                    } else {
                        "COLD_CELL_COPY2"
                    }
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
                    if matches!(step, Create(_)) {
                        "CG"
                    } else {
                        "CANVAS"
                    }
                }
                End(i) => {
                    live[i] = false;
                    "CGEND"
                }
                Show(i, v) => {
                    visible[i] = v;
                    if v {
                        "SHOW"
                    } else {
                        "HIDE"
                    }
                }
                Copy(a, b, attrs, _) => {
                    if attrs {
                        visible[b] = visible[a];
                    } else if !live[b] {
                        visible[b] = true;
                    }
                    live[b] = true;
                    if attrs {
                        "COPY"
                    } else {
                        "COPY2"
                    }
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
                    if linear {
                        "SIZE2_TO"
                    } else {
                        "SIZE_TO"
                    }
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
                AffinePicture(false, x, y) if x.abs() > 1 || y.abs() > 1 => {
                    group_picture = Some("SCALE_GROUP")
                }
                AffinePicture(true, x, y) if x.abs() > 1 || y.abs() > 1 => {
                    screen_picture = Some("SCALE_SCREEN")
                }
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
                ScreenCopy(_) if alpha[1] < 255 && screen_picture.is_none() => {
                    sources[3] = Some("ALPHA_FILL")
                }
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
                CellTint(i, _) if sources[i] == Some("COLD_CELL") => {
                    sources[i] = Some("COLD_TINTED_CELL")
                }
                Scale(i, ..) if sources[i] == Some("COLD_TINTED_CELL") => {
                    sources[i] = Some("COLD_SCALED_CELL")
                }
                CellDraw(_, i, ..)
                    if sources[i] == Some("TEXT")
                        && matches!(op, "ALPHA_CELL_MERGE" | "ALPHA_CELL_MERGE2") =>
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
            *self
                .states
                .entry((op, layers, shown, rendered))
                .or_default() += 1;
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

fn git(args: &[&str]) -> String {
    std::process::Command::new("git")
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".into())
}

pub(super) fn run(tier: &str) {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    let root = std::env::var_os("YU_MATRIX_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/render-campaigns")
        });
    fs::create_dir_all(&root).unwrap();
    let seeds = match tier {
        "quick" => 0..1_000,
        "fixed" => 0..FIXED_END,
        "incremental" => reserve(&root, 50_000).unwrap(),
        "deep" => reserve(&root, 1_000_000).unwrap(),
        "release" => reserve(&root, 10_000_000).unwrap(),
        _ => panic!("unknown matrix tier: {tier}"),
    };
    let gpu = tier != "fixed" && std::env::var("YU_MATRIX_GPU").as_deref() == Ok("1");
    let backend = if gpu { "gpu" } else { "soft" };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = root.join(format!("{tier}-{}-{}-{stamp}.tsv", seeds.start, seeds.end));
    let mut log = fs::File::create_new(&path).unwrap();
    let version = Sha256::new()
        .chain_update(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/capture/matrix.rs"
        )))
        .chain_update(include_bytes!("affine.rs"))
        .chain_update(include_bytes!("blend.rs"))
        .chain_update(include_bytes!("transition.rs"))
        .chain_update(include_bytes!("text.rs"))
        .chain_update(include_bytes!("region.rs"))
        .chain_update(include_bytes!("merge.rs"))
        .chain_update(include_bytes!("campaign.rs"))
        .finalize();
    let commit = git(&["rev-parse", "HEAD"]);
    let modified = !git(&[
        "status",
        "--porcelain",
        "--",
        "src/capture.rs",
        "src/capture/tests",
    ])
    .is_empty();
    writeln!(
        log,
        "generator_sha256\t{version:x}\ncommit\t{commit}\nmodified\t{modified}"
    )
    .unwrap();
    writeln!(log, "tier\t{tier}\nbackend\t{backend}").unwrap();
    writeln!(log, "start\t{}\nend_exclusive\t{}", seeds.start, seeds.end).unwrap();
    eprintln!("matrix: {tier} {seeds:?} {backend} {}", path.display());
    let mut runner = Runner::new(gpu);
    let mut stats = Stats::default();
    let mut failure = None;
    for seed in seeds {
        if let Err(detail) = check_seed(&mut runner, seed, &mut stats) {
            failure = Some(detail);
            break;
        }
        if stats.sequences % 10_000 == 0 {
            writeln!(
                log,
                "checkpoint\t{seed}\t{}\t{}",
                stats.sequences, stats.commands
            )
            .unwrap();
        }
    }
    let summary = format!(
        "sequences\t{}\ncommands\t{}\nframes\t{}\nunique_states\t{}\nunique_pairs\t{}\nunique_triples\t{}",
        stats.sequences,
        stats.commands,
        stats.frames,
        stats.states.len(),
        stats.pairs.len(),
        stats.triples.len()
    );
    let mut log = std::io::BufWriter::new(log);
    writeln!(log, "{summary}").unwrap();
    let failure = failure.or_else(|| stats.missing_consumers());
    for ((source, op), n) in stats.consumers {
        writeln!(log, "consumer\t{source}\t{op}\t{n}").unwrap();
    }
    for ((op, live, visible, rendered), n) in stats.states {
        writeln!(
            log,
            "state\t{op}\t{live:04b}\t{visible:04b}\t{rendered}\t{n}"
        )
        .unwrap();
    }
    for ([a, b], n) in stats.pairs {
        writeln!(log, "pair\t{a}\t{b}\t{n}").unwrap();
    }
    for ([a, b, c], n) in stats.triples {
        writeln!(log, "triple\t{a}\t{b}\t{c}\t{n}").unwrap();
    }
    if let Some(detail) = failure {
        writeln!(log, "failure\t{detail:?}\nstatus\tfailed").unwrap();
        log.flush().unwrap();
        panic!("{detail}");
    }
    writeln!(log, "status\tpassed").unwrap();
    log.flush().unwrap();
    eprintln!(
        "matrix: {tier} passed, {} unsupported=0 skipped=0 replay=0",
        summary.replace(['\t', '\n'], " ")
    );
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
