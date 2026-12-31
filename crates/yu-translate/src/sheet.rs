use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use yu_font::GlyphSheet;
use yu_font::GlyphSheetBuilder;
use yu_font::SheetBytes;
use yu_font::SheetStyle;
use yu_font::source::FontSource;
use yu_font::vertical_form;
use yu_format::key::SCRIPT_KEY;
use yu_format::script::yscm::CommandTable;
use yu_format::script::ysvr::VarDecls;
use yu_format::text::TextCodec;
use yu_model::expr;
use yu_model::tables::ScriptFile;
use yu_model::tables::VarImage;
use yu_model::tables::VarInit;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;

use crate::compile::compile_dir;
use crate::compile::err;
use crate::compile::find_scenario_dirs;
use crate::compile::open_game_source;
use crate::compile::read_table_file;
use crate::compile::walk_files;

pub const DEFAULT_STYLES: &str = "26x27b";
pub const PYFTSUBSET: &str = "pyftsubset";
pub const BASE_CHARSET: &str = concat!(
    " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~",
    "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ¡¢£¤¥¦§¨©ª«¬®¯°±²³´µ¶·¸¹º»¼½¾¿",
    "ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ",
    "、。〃〈〉《》「」『』【】〔〕〖〗〘〙〚〛〜〝〞〟〰〾〿",
    "！＂＃％＆＇（）＊＋，－．／０１２３４５６７８９：；＜＝＞？＠ＡＢＣＤＥＦＧＨＩＪＫＬＭＮＯＰＱＲＳＴＵＶＷＸＹＺ［＼］＾＿｀ａｂｃｄｅｆｇｈｉｊｋｌｍｎｏｐｑｒｓｔｕｖｗｘｙｚ｛｜｝～",
    "　、。·‥…¨〃­―∥‘’“”′″※〒℃Å‰‰‰‰♯♭♪†‡¶◯",
    "→←↑↓↔⇄⇅⇐⇒⇑⇓⇔◆◇○◎●★☆☑☒☑✓✔✕✖△▲▽▼▷◁□■",
    "ぁあぃいぅうぇえぉおかがきぎくぐけげこごさざしじすずせぜそぞただちぢっつづてでとどなにぬねのはばぱひびぴふぶぷへべぺほぼぽまみむめもゃやゅゆょよらりるれろゎわゐゑをんゔ",
    "ァアィイゥウェエォオカガキギクグケゲコゴサザシジスズセゼソゾタダチヂッツヅテデトドナニヌネノハバパヒビピフブプヘベペホボポマミムメモャヤュユョヨラリルレロヮワヰヱヲンヴヵヶ",
    "０１２３４５６７８９ＡＢＣＤＥＦＧＨＩＪＫＬＭＮＯＰＱＲＳＴＵＶＷＸＹＺａｂｃｄｅｆｇｈｉｊｋｌｍｎｏｐｑｒｓｔｕｖｗｘｙｚ",
);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlyphSheetReport {
    pub chars: usize,
    pub groups: usize,
    pub glyphs: usize,
    pub styles: Vec<SheetStyle>,
    pub script_styles: Vec<SheetStyle>,
    pub missing_fonts: Vec<String>,
    pub raw_bytes: usize,
    pub index_bytes: usize,
    pub blocks: usize,
}

pub struct GlyphSheetRequest<'a> {
    pub game: &'a Path,
    pub translate_dir: Option<&'a Path>,
    pub subtitles_dir: Option<&'a Path>,
    pub fonts: &'a [PathBuf],
    pub styles: &'a [SheetStyle],
}

pub fn styles_from_log(text: &str) -> Vec<SheetStyle> {
    let mut styles: Vec<SheetStyle> = text
        .lines()
        .filter_map(|line| {
            let mut columns = line.split('\t');
            let _family = columns.next()?;
            let style = SheetStyle {
                sx: columns.next()?.trim().parse().ok()?,
                sy: columns.next()?.trim().parse().ok()?,
                bold: columns.next()?.trim() == "1",
            };
            (style.sx != 0 && style.sy != 0).then_some(style)
        })
        .collect();
    styles.sort();
    styles.dedup();
    styles
}

pub fn parse_styles(list: &str) -> Result<Vec<SheetStyle>, String> {
    if list.trim().is_empty() {
        return Ok(Vec::new());
    }
    list.split(',')
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .map(|item| {
            SheetStyle::parse(item)
                .ok_or_else(|| format!("bad glyph style {item:?}: expected SIZE, SIZExSIZE or SIZExSIZEb"))
        })
        .collect()
}

pub fn script_font_styles(game: &Path) -> Result<Vec<SheetStyle>, String> {
    let source = open_game_source(game)?;
    collect_font_styles(source.as_ref())
        .map(|styles| styles.into_iter().collect())
        .map_err(|d| d.to_string())
}

pub struct Corpus {
    pub chars: BTreeSet<char>,
    pub script_styles: BTreeSet<SheetStyle>,
}

pub fn collect_corpus(
    game: &Path,
    translate_dir: Option<&Path>,
    subtitles_dir: Option<&Path>,
) -> Result<Corpus, String> {
    let source = open_game_source(game)?;
    let mut chars = BTreeSet::new();
    for ch in BASE_CHARSET.chars() {
        chars.insert(ch);
    }
    let script_bytes = collect_script_bytes(source.as_ref()).map_err(|d| d.to_string())?;
    let loaded = match translate_dir {
        Some(translate_dir) => Some(
            compile_dir(translate_dir, source.as_ref(), SCRIPT_KEY, false)
                .map_err(|e| format!("compile translation {}: {e}", translate_dir.display()))?,
        ),
        None => None,
    };
    let mut codec = TextCodec::new();
    if let Some(tunnel) = loaded.as_ref().and_then(|loaded| loaded.tunnel.as_ref()) {
        codec = TextCodec::with_tunnel(tunnel);
    }
    if let Some(loaded) = &loaded {
        for bytes in loaded.table.iter_strings() {
            for ch in decode_chars(&codec, bytes) {
                chars.insert(ch);
            }
        }
    }
    for bytes in &script_bytes {
        for ch in decode_chars(&codec, bytes) {
            chars.insert(ch);
        }
    }
    if let Some(dir) = subtitles_dir {
        collect_subtitle_chars(dir, &mut chars)?;
    }
    let vertical: Vec<char> = chars.iter().filter_map(|&ch| vertical_form(ch)).collect();
    chars.extend(vertical);
    let script_styles = collect_font_styles(source.as_ref()).map_err(|d| d.to_string())?;
    Ok(Corpus { chars, script_styles })
}

pub fn cp932_repertoire() -> BTreeSet<char> {
    let mut chars = BTreeSet::new();
    let mut feed = |bytes: &[u8]| {
        let (decoded, invalid) = yu_format::codec::decode_lossy(bytes);
        if invalid == 0
            && let [ch] = decoded[..]
        {
            chars.insert(ch);
        }
    };
    for lead in (0x81..0xa0).chain(0xe0..0xf0) {
        for trail in (0x40..0x7f).chain(0x80..0xfd) {
            feed(&[lead as u8, trail as u8]);
        }
    }
    for byte in (0x20..0x7f).chain(0xa1..0xe0) {
        feed(&[byte as u8]);
    }
    chars
}

pub fn subset_font(font: &Path, out: &Path, extra: impl IntoIterator<Item = char>) -> Result<usize, String> {
    let mut chars = cp932_repertoire();
    chars.extend(extra);
    let ranges = unicode_ranges(&chars);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let tmp = out.with_extension("subsetting");
    let unicodes = out.with_extension("unicodes");
    std::fs::write(&unicodes, ranges).map_err(|e| format!("write {}: {e}", unicodes.display()))?;
    let status = std::process::Command::new(PYFTSUBSET)
        .arg(font)
        .arg(format!("--unicodes-file={}", unicodes.display()))
        .arg("--layout-features=*")
        .arg("--drop-tables+=fvar,gvar,HVAR,MVAR,STAT,avar,cvar")
        .arg(format!("--output-file={}", tmp.display()))
        .status();
    let written = match status {
        Ok(status) if status.success() => std::fs::metadata(&tmp)
            .map(|meta| meta.len() as usize)
            .map_err(|e| format!("stat {}: {e}", tmp.display()))?,
        Ok(status) => return Err(format!("{PYFTSUBSET} failed: {status}")),
        Err(_) => {
            eprintln!("yu-glyph-sheet: {PYFTSUBSET} not found; embedding the full font");
            std::fs::copy(font, &tmp).map_err(|e| format!("copy {}: {e}", font.display()))? as usize
        }
    };
    std::fs::rename(&tmp, out).map_err(|e| format!("rename {} -> {}: {e}", tmp.display(), out.display()))?;
    let _ = std::fs::remove_file(&unicodes);
    Ok(written)
}

fn unicode_ranges(chars: &BTreeSet<char>) -> String {
    let points: Vec<u32> = chars.iter().map(|ch| *ch as u32).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < points.len() {
        let start = points[i];
        let mut end = start;
        while i + 1 < points.len() && points[i + 1] == end + 1 {
            i += 1;
            end = points[i];
        }
        if !out.is_empty() {
            out.push(',');
        }
        if start == end {
            out.push_str(&format!("U+{start:04X}"));
        } else {
            out.push_str(&format!("U+{start:04X}-{end:04X}"));
        }
        i += 1;
    }
    out
}

pub fn build_glyph_sheet(request: GlyphSheetRequest<'_>) -> Result<(GlyphSheet, GlyphSheetReport), String> {
    let corpus = collect_corpus(request.game, request.translate_dir, request.subtitles_dir)?;
    let chars = corpus.chars;
    let script_styles = corpus.script_styles;
    let mut styles: BTreeSet<SheetStyle> = request.styles.iter().copied().collect();
    styles.extend(script_styles.iter().copied());

    let mut builder = GlyphSheetBuilder::new();
    let mut report = GlyphSheetReport {
        chars: chars.len(),
        ..GlyphSheetReport::default()
    };
    let mut seen_groups = BTreeSet::new();
    for font_path in request.fonts {
        let bytes = std::fs::read(font_path).map_err(|e| format!("read {}: {e}", font_path.display()))?;
        let font_source =
            FontSource::from_bytes(bytes).map_err(|e| format!("open font {}: {e:?}", font_path.display()))?;
        let Some(entry) = font_source.catalog().first() else {
            report.missing_fonts.push(font_path.display().to_string());
            continue;
        };
        for &style in &styles {
            let Some(group) = builder.group(&font_source, entry.face, style) else {
                continue;
            };
            seen_groups.insert(style);
            report.groups += 1;
            for &ch in &chars {
                if builder.add(&font_source, group, ch) {
                    report.glyphs += 1;
                }
            }
        }
    }
    let sheet = builder.finish();
    let summary = GlyphSheet::peek(sheet.to_bytes()).map_err(|d| format!("peek fresh sheet: {d:?}"))?;
    report.index_bytes = summary.index_bytes;
    report.blocks = summary.blocks;
    report.styles = seen_groups.into_iter().collect();
    report.script_styles = script_styles.into_iter().collect();
    report.raw_bytes = sheet.byte_len();
    Ok((sheet, report))
}

pub fn decode_chars(codec: &TextCodec<'_>, bytes: &[u8]) -> Vec<char> {
    let (decoded, _) = codec.decode_lossy(bytes);
    decoded
        .into_iter()
        .filter(|&ch| ch != char::REPLACEMENT_CHARACTER && !ch.is_control())
        .collect()
}

fn collect_script_bytes(source: &dyn DataSource) -> Result<Vec<Vec<u8>>, yu_diag::Diag> {
    let mut out = Vec::new();
    if let Ok(ysv_bytes) = read_table_file(source, b"ysbin/ysv.ybn")
        && let Ok(vars) = VarDecls::parse(&ysv_bytes, b"ysbin/ysv.ybn")
        && let Ok(vars) = VarImage::from_format(vars)
    {
        for record in &vars.records {
            if let VarInit::Str(bytes) = &record.init {
                out.push(bytes.clone());
            }
        }
    }
    let ysc_bytes = read_table_file(source, b"ysbin/ysc.ybn")?;
    let yscm = CommandTable::parse(&ysc_bytes, b"ysbin/ysc.ybn").map_err(|d| err(d.to_string()))?;
    let list_bytes = read_table_file(source, b"ysbin/yst_list.ybn")?;
    let list = yu_format::script::ystl::ScriptList::parse(&list_bytes, b"ysbin/yst_list.ybn")
        .map_err(|d| err(d.to_string()))?;
    for entry in &list.entries {
        if entry.var_count == u32::MAX || entry.label_count == u32::MAX {
            continue;
        }
        let name = format!("ysbin/yst{:05}.ybn", entry.index);
        let key = LookupKey::new(name.as_bytes()).map_err(|d| err(d.to_string()))?;
        let bytes = source
            .open(&key)
            .map_err(|d| err(format!("glyph sheet scan: failed to load script {}: {d}", entry.index)))?;
        let script = ScriptFile::parse_with_table(entry.index, &bytes, SCRIPT_KEY, &yscm)
            .map_err(|d| err(format!("glyph sheet scan: failed to parse script {}: {d}", entry.index)))?;
        for window in &script.windows {
            if let Some(payload) = script.window_payload(window) {
                out.push(payload.to_vec());
            }
        }
    }
    let mut dirs = Vec::new();
    find_scenario_dirs(source, &[], 0, &mut dirs)?;
    for (dir_name, dir_bytes) in dirs {
        let mut files = Vec::new();
        walk_files(source, &dir_bytes, &dir_name, 0, &mut files)?;
        for (_rel, name_bytes) in files {
            let key = LookupKey::new(&name_bytes).map_err(|d| err(d.to_string()))?;
            out.push(
                source
                    .open(&key)
                    .map_err(|d| err(format!("glyph sheet scan: scenario {}: {d}", dir_name)))?,
            );
        }
    }
    Ok(out)
}

fn collect_subtitle_chars(dir: &Path, chars: &mut BTreeSet<char>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("read {}: {e}", dir.display()))?.path();
        if path.extension().is_none_or(|ext| !ext.eq_ignore_ascii_case("ass")) {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        for ch in text.chars() {
            if !ch.is_ascii() || ch.is_ascii_graphic() || ch == ' ' {
                chars.insert(ch);
            }
        }
    }
    Ok(())
}

pub fn collect_font_styles(source: &dyn DataSource) -> Result<BTreeSet<SheetStyle>, yu_diag::Diag> {
    let ysc_bytes = read_table_file(source, b"ysbin/ysc.ybn")?;
    let yscm = CommandTable::parse(&ysc_bytes, b"ysbin/ysc.ybn").map_err(|d| err(d.to_string()))?;
    let list_bytes = read_table_file(source, b"ysbin/yst_list.ybn")?;
    let list = yu_format::script::ystl::ScriptList::parse(&list_bytes, b"ysbin/yst_list.ybn")
        .map_err(|d| err(d.to_string()))?;
    let mut styles = BTreeSet::new();
    for entry in &list.entries {
        if entry.var_count == u32::MAX || entry.label_count == u32::MAX {
            continue;
        }
        let name = format!("ysbin/yst{:05}.ybn", entry.index);
        let key = LookupKey::new(name.as_bytes()).map_err(|d| err(d.to_string()))?;
        let Ok(bytes) = source.open(&key) else {
            continue;
        };
        let Ok(script) = ScriptFile::parse_with_table(entry.index, &bytes, SCRIPT_KEY, &yscm) else {
            continue;
        };
        for pc in 0..script.group_count() {
            let Some(group) = script.group(pc) else {
                break;
            };
            let Some(command) = yscm.commands.get(usize::from(group.opcode)) else {
                continue;
            };
            if command.name.as_ref() != "FONT" {
                continue;
            }
            let (mut sx, mut sy, mut size, mut bold) = (None, None, None, None);
            for window in script.group_windows(pc) {
                let Some(arg) = command.args.get(usize::from(window.slot)) else {
                    continue;
                };
                let Some(payload) = script.window_payload(window) else {
                    continue;
                };
                let value = yu_model::expr::decode(payload)
                    .ok()
                    .and_then(|instrs| expr::const_value_instrs(&instrs));
                let Some(value) = value else {
                    continue;
                };
                match arg.name.as_ref() {
                    "SX" => sx = value.as_int(),
                    "SY" => sy = value.as_int(),
                    "SIZE" => size = value.as_int(),
                    "BOLD" => bold = value.as_int().map(|v| v != 0),
                    _ => {}
                }
            }
            if size.is_some() {
                sx = size;
                sy = size;
            }
            let (Some(sx), Some(sy)) = (sx, sy) else {
                continue;
            };
            let (Ok(sx), Ok(sy)) = (u16::try_from(sx), u16::try_from(sy)) else {
                continue;
            };
            styles.insert(SheetStyle {
                sx,
                sy,
                bold: bold.unwrap_or(false),
            });
        }
    }
    Ok(styles)
}

pub fn read_sheet(path: &Path) -> Result<GlyphSheet, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    GlyphSheet::parse(SheetBytes::new(bytes)).map_err(|d| format!("parse {}: {d:?}", path.display()))
}

pub fn write_sheet(path: &Path, sheet: &GlyphSheet) -> Result<usize, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, sheet.to_bytes()).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("rename {} -> {}: {e}", tmp.display(), path.display()))?;
    Ok(sheet.byte_len())
}
