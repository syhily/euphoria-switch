use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use yu_font::{
    CacheLimits, FaceOrigin, FontRenderer, FontSource, Outline, OutlineJoin, Rgb, StylePolicy,
    TextStyle,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubtitleLine {
    pub start_ms: u64,
    pub end_ms: u64,

    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubtitleTrack {
    pub lines: Vec<SubtitleLine>,
}

impl SubtitleTrack {
    #[must_use]
    pub fn line_at(&self, ms: u64) -> Option<(usize, &SubtitleLine)> {
        let index = self
            .lines
            .partition_point(|line| line.start_ms <= ms)
            .checked_sub(1)?;
        let line = &self.lines[index];
        (ms < line.end_ms).then_some((index, line))
    }
}

#[derive(Clone, Debug, Default)]
pub struct SubtitleStore {
    tracks: BTreeMap<String, SubtitleTrack>,
}

impl SubtitleStore {
    #[must_use]
    pub fn load_dir(dir: &Path) -> Option<Self> {
        let entries = std::fs::read_dir(dir).ok()?;
        let mut tracks = BTreeMap::new();
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(stem) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_ascii_lowercase)
            else {
                continue;
            };
            if !path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ass"))
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(track) = parse_ass(&bytes) else {
                continue;
            };
            if track.lines.is_empty() {
                continue;
            }
            tracks.insert(stem, track);
        }
        (!tracks.is_empty()).then_some(Self { tracks })
    }

    #[must_use]
    pub fn discover(root: &Path) -> Option<Self> {
        Self::discover_with_fallback(root, None)
    }

    #[must_use]
    pub fn discover_with_fallback(root: &Path, fallback: Option<&Path>) -> Option<Self> {
        let mut candidates: Vec<PathBuf> = vec![root.join("subtitles")];
        if let Some(fallback_root) = fallback {
            candidates.push(fallback_root.join("subtitles"));
        }
        if let Some(parent) = root.parent() {
            candidates.push(parent.join("switch").join("assets").join("subtitles"));
        }
        candidates
            .iter()
            .find_map(|dir| Self::load_dir(dir))
            .inspect(|store| {
                log::info!(
                    target: "yu-engine::subtitles",
                    "[subtitles] loaded {} subtitle tracks: {:?}",
                    store.tracks.len(),
                    store.tracks.keys().collect::<Vec<_>>()
                );
            })
    }

    #[must_use]
    pub fn track_for_key(&self, raw: &[u8]) -> Option<&SubtitleTrack> {
        let stem = normalize_stem(raw)?;
        self.tracks.get(&stem)
    }

    #[must_use]
    pub fn track_names(&self) -> Vec<&str> {
        self.tracks.keys().map(String::as_str).collect()
    }
}

#[must_use]
pub fn normalize_stem(raw: &[u8]) -> Option<String> {
    let start = raw
        .iter()
        .rposition(|&b| b == b'/' || b == b'\\')
        .map_or(0, |pos| pos + 1);
    let rest = &raw[start..];
    let end = rest.iter().position(|&b| b == b'.').unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    let stem = &rest[..end];
    if stem.is_empty() {
        return None;
    }
    Some(
        stem.iter()
            .map(|&b| b.to_ascii_lowercase() as char)
            .collect(),
    )
}

fn parse_ass_time(value: &str) -> Option<u64> {
    let (clock, centis) = value.rsplit_once('.')?;
    let mut parts = clock.split(':');
    let hours: u64 = parts.next()?.trim().parse().ok()?;
    let minutes: u64 = parts.next()?.trim().parse().ok()?;
    let seconds: u64 = parts.next()?.trim().parse().ok()?;
    let centis: u64 = centis.trim().parse().ok()?;
    Some(hours * 3_600_000 + minutes * 60_000 + seconds * 1_000 + centis * 10)
}

fn strip_ass_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut in_tag = false;
    while let Some(ch) = chars.next() {
        if in_tag {
            if ch == '}' {
                in_tag = false;
            }
            continue;
        }
        match ch {
            '{' => in_tag = true,
            '\\' => match chars.peek() {
                Some('N' | 'n') => {
                    chars.next();
                    out.push('\n');
                }
                Some('h') => {
                    chars.next();
                    out.push(' ');
                }
                Some('\\') => {
                    chars.next();
                    out.push('\\');
                }
                Some('{') => {
                    chars.next();
                    out.push('{');
                }
                Some('}') => {
                    chars.next();
                    out.push('}');
                }
                _ => out.push('\\'),
            },
            _ => out.push(ch),
        }
    }
    out.trim().to_string()
}

pub fn parse_ass(bytes: &[u8]) -> Result<SubtitleTrack, String> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let mut in_events = false;
    let mut columns: Vec<&str> = Vec::new();
    let mut lines = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_events = line.eq_ignore_ascii_case("[events]");
            columns.clear();
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(rest) = strip_key(line, "format") {
            columns = rest.split(',').map(str::trim).collect();
            continue;
        }
        let Some(rest) = strip_key(line, "dialogue") else {
            continue;
        };
        if columns.is_empty() {
            columns = [
                "layer", "start", "end", "style", "name", "marginl", "marginr", "marginv",
                "effect", "text",
            ]
            .to_vec();
        }
        let Some((start, end, body)) = extract_event(&columns, rest) else {
            continue;
        };
        let (Some(start), Some(end)) = (parse_ass_time(start), parse_ass_time(end)) else {
            return Err(format!("unparseable time: {start} / {end}"));
        };
        if end <= start {
            continue;
        }
        let body = strip_ass_text(body);
        if body.is_empty() {
            continue;
        }
        lines.push(SubtitleLine {
            start_ms: start,
            end_ms: end,
            text: body,
        });
    }
    lines.sort_unstable_by_key(|line| (line.start_ms, line.end_ms));
    Ok(SubtitleTrack { lines })
}

fn strip_key<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (head, tail) = line.split_once(':')?;
    head.trim()
        .eq_ignore_ascii_case(key)
        .then(|| tail.trim_start())
}

fn extract_event<'a>(columns: &[&str], rest: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    let start_at = columns
        .iter()
        .position(|&c| c.eq_ignore_ascii_case("start"))?;
    let end_at = columns
        .iter()
        .position(|&c| c.eq_ignore_ascii_case("end"))?;
    let text_at = columns
        .iter()
        .position(|&c| c.eq_ignore_ascii_case("text"))?;

    let fields: Vec<&str> = rest.splitn(text_at.max(1) + 1, ',').collect();
    let start = fields.get(start_at)?.trim();
    let end = fields.get(end_at)?.trim();
    let text = fields.get(text_at)?.trim();
    Some((start, end, text))
}

pub struct SubtitleBitmap {
    pub width: u32,
    pub height: u32,

    pub rgba: Vec<u8>,
}

pub struct SubtitleRasterizer {
    renderer: FontRenderer,
    sy: u16,

    line_gap: u16,
    style: TextStyle,
}

impl SubtitleRasterizer {
    pub fn new(font_bytes: &[Vec<u8>], viewport_h: i64) -> Result<Self, String> {
        let Some(bytes) = font_bytes.first() else {
            return Err(
                "no host font bytes (not injected by the host); subtitles disabled".to_string(),
            );
        };
        let source = FontSource::from_bytes(bytes.clone(), FaceOrigin::Embedded)
            .map_err(|d| format!("font parse failed: {d}"))?;
        let face = source
            .default_face()
            .map_err(|d| format!("the font has no default face: {d}"))?;
        let scale = viewport_h.max(1) as f64 / 806.0;
        let sy = ((30.0 * scale).round() as i64).clamp(16, 64) as u16;
        let outline_px = ((3.0 * scale).round() as i64).clamp(1, 6) as u8;
        let mut style = TextStyle::engine_default(face);
        style.sx = sy;
        style.sy = sy;
        style.color = Rgb::WHITE;
        style.outline = Some(Outline {
            width: outline_px,
            color: Rgb::BLACK,
            join: OutlineJoin::Round,
        });

        let mut renderer = FontRenderer::new(source, CacheLimits::default());
        if renderer
            .render_glyph('永', &style, StylePolicy::Strict)
            .is_err()
        {
            style.outline = None;
        }
        Ok(Self {
            line_gap: sy + sy * 35 / 100,
            renderer,
            sy,
            style,
        })
    }

    #[must_use]
    pub fn render(&mut self, text: &str) -> SubtitleBitmap {
        let pad = self
            .style
            .outline
            .as_ref()
            .map_or(2, |o| i32::from(o.width) + 2);
        let line_step = i32::from(self.line_gap);

        let mut placed: Vec<(std::sync::Arc<yu_font::GlyphImage>, i32, i32)> = Vec::new();
        let mut max_width = 0i32;
        for (index, line) in text.split('\n').enumerate() {
            let baseline = pad + i32::from(self.sy) + index as i32 * line_step;
            let mut pen = pad;
            for ch in line.chars() {
                let Ok(image) = self
                    .renderer
                    .render_glyph(ch, &self.style, StylePolicy::Strict)
                else {
                    continue;
                };
                pen += image.advance / 256;
                placed.push((
                    std::sync::Arc::clone(&image),
                    pen + image.left,
                    baseline + image.top,
                ));
            }
            max_width = max_width.max(pen + pad);
        }
        let width = max_width.max(1) as u32;
        let height = (pad
            + i32::from(self.sy)
            + text.split('\n').count().saturating_sub(1) as i32 * line_step
            + pad)
            .max(1) as u32;
        let mut rgba = vec![0u8; width as usize * height as usize * 4];
        for (image, x, y) in placed {
            blit_glyph(&mut rgba, width, height, &image, x, y);
        }
        SubtitleBitmap {
            width,
            height,
            rgba,
        }
    }
}

fn blit_glyph(
    canvas: &mut [u8],
    canvas_w: u32,
    canvas_h: u32,
    image: &yu_font::GlyphImage,
    at_x: i32,
    at_y: i32,
) {
    for row in 0..image.height as i32 {
        let cy = at_y + row;
        if cy < 0 || cy >= canvas_h as i32 {
            continue;
        }
        for col in 0..image.width as i32 {
            let cx = at_x + col;
            if cx < 0 || cx >= canvas_w as i32 {
                continue;
            }
            let src = ((row * image.width as i32 + col) * 4) as usize;
            let dst = ((cy * canvas_w as i32 + cx) * 4) as usize;
            let alpha = image.rgba[src + 3] as u32;
            if alpha == 0 {
                continue;
            }

            for ch in 0..3 {
                let src_c = u32::from(image.rgba[src + ch]);
                let dst_c = u32::from(canvas[dst + ch]);
                canvas[dst + ch] = ((src_c * alpha + dst_c * (255 - alpha)) / 255) as u8;
            }
            let dst_a = u32::from(canvas[dst + 3]);
            canvas[dst + 3] = (alpha + dst_a * (255 - alpha) / 255).max(alpha) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\u{feff}[Script Info]\r\nTitle: t\r\n\r\n\
        [Aegisub Project Garbage]\r\nAudio File: miy_comment.ogg\r\n\r\n\
        [V4+ Styles]\r\nFormat: Name, Fontname\r\nStyle: Default,黑体\r\n\r\n\
        [Events]\r\n\
        Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\r\n\
        Dialogue: 0,0:00:00.29,0:00:02.10,Default,,0,0,0,,各位。\r\n\
        Dialogue: 0,0:00:02.10,0:00:07.50,Default,,0,0,0,,通关游戏的各位，{\\i1}大家好{\\i0}。\\N下一行。\r\n\
        Dialogue: 0,0:00:07.50,0:00:17.78,Default,,0,0,0,,带逗号,的文本\r\n\
        Dialogue: 0,0:00:17.78,0:00:17.78,Default,,0,0,0,,零长\r\n";

    #[test]
    fn parses_dialogues_with_tags_and_commas() {
        let track = parse_ass(SAMPLE.as_bytes()).unwrap();
        assert_eq!(track.lines.len(), 3, "zero-length subtitles are dropped");
        assert_eq!(track.lines[0].start_ms, 290);
        assert_eq!(track.lines[0].end_ms, 2_100);
        assert_eq!(track.lines[0].text, "各位。");
        assert_eq!(track.lines[1].text, "通关游戏的各位，大家好。\n下一行。");
        assert_eq!(track.lines[2].text, "带逗号,的文本");
    }

    #[test]
    fn line_at_is_start_inclusive_end_exclusive() {
        let track = parse_ass(SAMPLE.as_bytes()).unwrap();
        assert!(track.line_at(0).is_none());
        assert_eq!(track.line_at(290).unwrap().0, 0);

        assert_eq!(track.line_at(2_100).unwrap().0, 1);
        assert_eq!(track.line_at(2_099).unwrap().0, 0);
        assert_eq!(track.line_at(17_779).map(|(i, _)| i), Some(2));
        assert!(
            track.line_at(17_780).is_none(),
            "the last entry's end is excluded"
        );
    }

    #[test]
    fn bad_time_is_explicit_error() {
        let src = "[Events]\nFormat: Layer, Start, End, Text\nDialogue: 0,x,1,,文本\n";
        assert!(parse_ass(src.as_bytes()).is_err());
    }

    #[test]
    fn stems_match_game_resources() {
        assert_eq!(normalize_stem(b"pac/OP.ypf").as_deref(), Some("op"));
        assert_eq!(normalize_stem(b"pac\\OP.ypf").as_deref(), Some("op"));
        assert_eq!(
            normalize_stem(b"voice/nem_comment.ogg").as_deref(),
            Some("nem_comment")
        );
        assert_eq!(
            normalize_stem(b"voice/kan_coment.ogg").as_deref(),
            Some("kan_coment")
        );
        assert_eq!(
            normalize_stem(b"NAT_COMMENTE.ASS").as_deref(),
            Some("nat_commente")
        );
        assert_eq!(normalize_stem(b"bare").as_deref(), Some("bare"));
        assert_eq!(normalize_stem(b"dir/.hidden"), None);
        assert_eq!(normalize_stem(b""), None);
    }

    #[test]
    fn track_lookup_is_case_insensitive_by_stem() {
        let mut store = SubtitleStore::default();
        let track = parse_ass(SAMPLE.as_bytes()).unwrap();
        store.tracks.insert("op".to_string(), track);
        assert!(store.track_for_key(b"pac/OP.ypf").is_some());
        assert!(store.track_for_key(b"op.mpg").is_some());
        assert!(store.track_for_key(b"voice/nem_comment.ogg").is_none());
    }

    #[test]
    fn load_dir_maps_by_file_stem() {
        let base = std::env::temp_dir().join(format!("yu-subtitles-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("OP.ASS"), SAMPLE.as_bytes()).unwrap();
        std::fs::write(base.join("empty.ass"), b"[Events]\n").unwrap();
        std::fs::write(base.join("readme.txt"), b"not a subtitle").unwrap();
        let store = SubtitleStore::load_dir(&base).unwrap();
        assert_eq!(store.track_names(), vec!["op"]);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn missing_dir_is_none() {
        assert!(SubtitleStore::load_dir(Path::new("/nonexistent-dir-for-test")).is_none());
    }
}
