mod ass;
mod rasterizer;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

pub use ass::parse_ass;
use ass::parse_ass_with_kind;
pub use rasterizer::SubtitleRasterizer;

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
        let index = self.lines.partition_point(|line| line.start_ms <= ms).checked_sub(1)?;
        let line = &self.lines[index];
        (ms < line.end_ms).then_some((index, line))
    }
}

#[derive(Clone, Debug, Default)]
pub struct SubtitleStore {
    pub tracks: BTreeMap<String, SubtitleTrack>,
    pub voice_tracks: BTreeSet<String>,
}

impl SubtitleStore {
    #[must_use]
    pub fn from_files<'a, I>(files: I) -> Option<Self>
    where
        I: IntoIterator<Item = (&'a [u8], &'a [u8])>,
    {
        let mut tracks = BTreeMap::new();
        let mut voice_tracks = BTreeSet::new();
        for (name, bytes) in files {
            let name = String::from_utf8_lossy(name);
            let stem = std::path::Path::new(name.as_ref())
                .file_stem()
                .map_or_default(|s| s.to_string_lossy().to_ascii_lowercase());
            if stem.is_empty() {
                continue;
            }
            if let Ok((track, is_voice)) = parse_ass_with_kind(bytes)
                && !track.lines.is_empty()
            {
                if is_voice {
                    voice_tracks.insert(stem.clone());
                }
                tracks.insert(stem, track);
            }
        }
        if tracks.is_empty() {
            None
        } else {
            log::info!(
                target: "yu-engine::subtitles",
                "[subtitles] loaded {} embedded subtitle tracks: {:?}",
                tracks.len(),
                tracks.keys().collect::<Vec<_>>()
            );
            Some(Self { tracks, voice_tracks })
        }
    }

    #[must_use]
    pub fn load_dir(dir: &Path) -> Option<Self> {
        let entries = std::fs::read_dir(dir).ok()?;
        let mut tracks = BTreeMap::new();
        let mut voice_tracks = BTreeSet::new();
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
            let Ok((track, is_voice)) = parse_ass_with_kind(&bytes) else {
                continue;
            };
            if track.lines.is_empty() {
                continue;
            }
            if is_voice {
                voice_tracks.insert(stem.clone());
            }
            tracks.insert(stem, track);
        }
        (!tracks.is_empty()).then_some(Self { tracks, voice_tracks })
    }

    #[must_use]
    pub fn discover(root: &Path) -> Option<Self> {
        Self::load_dir(&root.join("subtitles")).inspect(|store| {
            log::info!(
                target: "yu-engine::subtitles",
                "[subtitles] loaded {} subtitle tracks from {}",
                store.tracks.len(),
                root.display(),
            );
        })
    }

    #[must_use]
    pub fn track_for_key(&self, raw: &[u8]) -> Option<&SubtitleTrack> {
        let stem = normalize_stem(raw)?;
        self.tracks.get(&stem)
    }

    pub fn voice_track_for_key(&self, raw: &[u8]) -> Option<&SubtitleTrack> {
        let stem = normalize_stem(raw)?;
        if !self.voice_tracks.contains(&stem) {
            return None;
        }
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
    Some(stem.iter().map(|&b| b.to_ascii_lowercase() as char).collect())
}

pub struct SubtitleBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn blit_glyph(canvas: &mut [u8], canvas_w: u32, canvas_h: u32, image: &yu_font::GlyphImage, at_x: i32, at_y: i32) {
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
