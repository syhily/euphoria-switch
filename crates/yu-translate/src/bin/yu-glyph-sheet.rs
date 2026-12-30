#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use yu_font::SheetStyle;
use yu_translate::sheet::DEFAULT_STYLES;
use yu_translate::sheet::GlyphSheetRequest;
use yu_translate::sheet::build_glyph_sheet;
use yu_translate::sheet::parse_styles;
use yu_translate::sheet::read_sheet;
use yu_translate::sheet::script_font_styles;
use yu_translate::sheet::styles_from_log;
use yu_translate::sheet::write_sheet;

fn main() {
    if let Err(error) = run(std::env::args_os().skip(1).map(PathBuf::from).collect()) {
        eprintln!("yu-glyph-sheet: {error}");
        std::process::exit(2);
    }
}

fn run(args: Vec<PathBuf>) -> Result<(), String> {
    let mut positional = Vec::new();
    let mut fonts = Vec::new();
    let mut styles = DEFAULT_STYLES.to_string();
    let mut subtitles: Option<PathBuf> = None;
    let mut watch = Vec::new();
    let mut styles_file: Option<PathBuf> = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_string_lossy().as_ref() {
            "--font" => fonts.push(iter.next().ok_or("--font needs a path")?),
            "--styles" => {
                styles = iter
                    .next()
                    .ok_or("--styles needs a list")?
                    .to_string_lossy()
                    .into_owned()
            }
            "--styles-file" => styles_file = Some(iter.next().ok_or("--styles-file needs a path")?),
            "--subtitles" => subtitles = Some(iter.next().ok_or("--subtitles needs a directory")?),
            "--watch" => watch.push(iter.next().ok_or("--watch needs a path")?),
            _ => positional.push(arg),
        }
    }
    if positional.len() < 2 || positional.len() > 3 {
        return Err(format!(
            "usage: yu-glyph-sheet <GAME_DATA_ROOT> <OUTPUT.yugs[.z]> [TRANSLATE_DIR] [--font PATH]... \
             [--styles 26x27b,24,24b] [--styles-file STYLES_LOG] [--subtitles DIR] [--watch PATH]...  \
             (default styles: {DEFAULT_STYLES})"
        ));
    }
    let mut iter = positional.into_iter();
    let game = iter.next().ok_or("missing GAME_DATA_ROOT")?;
    let out = iter.next().ok_or("missing OUTPUT")?;
    let translate_dir = iter.next();
    if fonts.is_empty() {
        return Err("pass at least one --font PATH".to_string());
    }
    let mut styles = parse_styles(&styles)?;
    if let Some(path) = styles_file {
        let logged = std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        styles.extend(styles_from_log(&logged));
        styles.sort();
        styles.dedup();
        watch.push(path);
    }
    styles.extend(script_font_styles(&game)?);
    styles.sort();
    styles.dedup();
    if let Some(reason) = stale_reason(&out, &styles, &watch) {
        println!("yu-glyph-sheet: regenerating {} ({reason})", out.display());
    } else {
        println!("yu-glyph-sheet: {} is up to date", out.display());
        return Ok(());
    }
    let (sheet, report) = build_glyph_sheet(GlyphSheetRequest {
        game: &game,
        translate_dir: translate_dir.as_deref(),
        subtitles_dir: subtitles.as_deref(),
        fonts: &fonts,
        styles: &styles,
    })?;
    let compressed = write_sheet(&out, &sheet)?;
    println!(
        "yu-glyph-sheet: wrote {} ({} raw bytes, {} file bytes; {} chars, {} groups, {} glyphs; script styles {:?}; sheet styles {:?})",
        out.display(),
        report.raw_bytes,
        compressed,
        report.chars,
        report.groups,
        report.glyphs,
        report.script_styles,
        report.styles
    );
    Ok(())
}

fn stale_reason(out: &Path, styles: &[SheetStyle], watch: &[PathBuf]) -> Option<String> {
    if !out.is_file() {
        return Some("missing".to_string());
    }
    let Ok(sheet) = read_sheet(out) else {
        return Some("unparseable".to_string());
    };
    let have = sheet.styles();
    if have != styles {
        return Some(format!("styles differ: baked {have:?}, requested {styles:?}"));
    }
    let Ok(baked) = std::fs::metadata(out).and_then(|meta| meta.modified()) else {
        return Some("no timestamp".to_string());
    };
    let mut newest = SystemTime::UNIX_EPOCH;
    for path in watch {
        newest = newest.max(newest_mtime(path));
    }
    (baked <= newest).then(|| "inputs changed".to_string())
}

fn newest_mtime(path: &Path) -> SystemTime {
    let Ok(meta) = std::fs::metadata(path) else {
        return SystemTime::UNIX_EPOCH;
    };
    let Ok(modified) = meta.modified() else {
        return SystemTime::UNIX_EPOCH;
    };
    if !meta.is_dir() {
        return modified;
    }
    let mut newest = modified;
    let Ok(entries) = std::fs::read_dir(path) else {
        return newest;
    };
    for entry in entries.flatten() {
        newest = newest.max(newest_mtime(&entry.path()));
    }
    newest
}
