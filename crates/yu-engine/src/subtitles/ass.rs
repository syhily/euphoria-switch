use crate::subtitles::SubtitleLine;
use crate::subtitles::SubtitleTrack;

pub(super) fn parse_ass_time(value: &str) -> Option<u64> {
    let (clock, centis) = value.rsplit_once('.')?;
    let mut parts = clock.split(':');
    let hours: u64 = parts.next()?.trim().parse().ok()?;
    let minutes: u64 = parts.next()?.trim().parse().ok()?;
    let seconds: u64 = parts.next()?.trim().parse().ok()?;
    let centis: u64 = centis.trim().parse().ok()?;
    Some(hours * 3_600_000 + minutes * 60_000 + seconds * 1_000 + centis * 10)
}

pub(super) fn strip_ass_text(raw: &str) -> String {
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
    parse_ass_with_kind(bytes).map(|(track, _)| track)
}

pub(super) fn parse_ass_with_kind(bytes: &[u8]) -> Result<(SubtitleTrack, bool), String> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let mut in_events = false;
    let mut is_voice = false;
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
        if !in_events && let Some(audio) = strip_key(line, "Audio File") {
            is_voice = is_audio_only_path(audio);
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
                "layer", "start", "end", "style", "name", "marginl", "marginr", "marginv", "effect", "text",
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
    Ok((SubtitleTrack { lines }, is_voice))
}

fn is_audio_only_path(raw: &str) -> bool {
    let name = raw.trim().to_ascii_lowercase();
    let name = name.rsplit(['/', '\\']).next().unwrap_or(&name);
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(ext, "ogg" | "opus" | "wav" | "mp3" | "flac" | "m4a")
}

fn strip_key<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (head, tail) = line.split_once(':')?;
    head.trim().eq_ignore_ascii_case(key).then(|| tail.trim_start())
}

fn extract_event<'a>(columns: &[&str], rest: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    let start_at = columns.iter().position(|&c| c.eq_ignore_ascii_case("start"))?;
    let end_at = columns.iter().position(|&c| c.eq_ignore_ascii_case("end"))?;
    let text_at = columns.iter().position(|&c| c.eq_ignore_ascii_case("text"))?;

    let fields: Vec<&str> = rest.splitn(text_at.max(1) + 1, ',').collect();
    let start = fields.get(start_at)?.trim();
    let end = fields.get(end_at)?.trim();
    let text = fields.get(text_at)?.trim();
    Some((start, end, text))
}
