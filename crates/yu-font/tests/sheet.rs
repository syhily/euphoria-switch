#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use yu_font::CacheLimits;
use yu_font::FontRenderer;
use yu_font::GlyphKey;
use yu_font::GlyphSheet;
use yu_font::GlyphSheetBuilder;
use yu_font::SheetBytes;
use yu_font::SheetStyle;
use yu_font::raster::RasterParams;
use yu_font::raster::Rasterizer;
use yu_font::source::FontSource;
use yu_font::style::StylePolicy;
use yu_font::style::TextStyle;
use yu_test_support::repo_bytes;

fn source() -> FontSource {
    FontSource::from_bytes(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()).unwrap()
}

fn style(source: &FontSource, sheet: SheetStyle, antialias: bool) -> TextStyle {
    let mut style = TextStyle::engine_default(source.catalog()[0].face);
    style.sx = sheet.sx;
    style.sy = sheet.sy;
    style.bold = sheet.bold;
    style.aa = if antialias {
        yu_font::style::AaMode::Grayscale
    } else {
        yu_font::style::AaMode::None
    };
    style
}

const REGULAR: SheetStyle = SheetStyle {
    sx: 24,
    sy: 24,
    bold: false,
};
const BOLD: SheetStyle = SheetStyle {
    sx: 24,
    sy: 24,
    bold: true,
};
const TALL_BOLD: SheetStyle = SheetStyle {
    sx: 26,
    sy: 27,
    bold: true,
};

#[test]
fn sheet_style_parses_sizes_pairs_and_bold() {
    assert_eq!(SheetStyle::parse("24"), Some(REGULAR));
    assert_eq!(SheetStyle::parse("24b"), Some(BOLD));
    assert_eq!(SheetStyle::parse("26x27b"), Some(TALL_BOLD));
    assert_eq!(SheetStyle::parse("26X27B"), Some(TALL_BOLD));
    assert_eq!(SheetStyle::parse("0"), None);
    assert_eq!(SheetStyle::parse("257"), None);
    assert_eq!(SheetStyle::parse("26x"), None);
    assert_eq!(SheetStyle::parse(""), None);
    assert_eq!(
        SheetStyle::square(26, true),
        SheetStyle {
            sx: 26,
            sy: 26,
            bold: true
        }
    );
    assert_eq!(
        "26x27b".parse::<SheetStyle>().unwrap(),
        TALL_BOLD,
        "FromStr accepts the same grammar"
    );
    assert!("bold".parse::<SheetStyle>().is_err());
}

#[test]
fn sheet_roundtrips_and_matches_freetype_bitmaps() {
    let source = source();
    let face = source.catalog()[0].face;
    let family = source.catalog()[0].name.clone();
    let chars = [
        '地', '獄', '変', '態', 'E', 'u', 'p', 'h', 'o', 'r', 'i', 'a', '1', '９', '、', '。',
    ];
    let mut builder = GlyphSheetBuilder::new();
    let regular = builder.group(&source, face, REGULAR).unwrap();
    let bold = builder.group(&source, face, BOLD).unwrap();
    let tall_bold = builder.group(&source, face, TALL_BOLD).unwrap();
    assert_ne!(bold, tall_bold, "sx/sy pairs are distinct groups");
    assert_eq!(
        builder.group(&source, face, REGULAR),
        Some(regular),
        "groups dedup by family, sx, sy and bold"
    );
    assert!(
        builder.group(&source, face, SheetStyle::default()).is_none(),
        "zero sizes are rejected"
    );
    assert!(
        builder
            .group(
                &source,
                face,
                SheetStyle {
                    sx: 0x101,
                    sy: 10,
                    bold: false
                }
            )
            .is_none(),
        "oversized styles are rejected"
    );
    for &ch in &chars {
        assert!(builder.add(&source, regular, ch), "{ch} rasterizes");
        assert!(builder.add(&source, bold, ch), "{ch} rasterizes bold");
        assert!(builder.add(&source, tall_bold, ch), "{ch} rasterizes tall bold");
    }
    assert!(!builder.add(&source, regular, ' '), "blank glyphs carry no coverage");
    let sheet = builder.finish();
    assert_eq!(sheet.group_count(), 3);
    assert_eq!(sheet.glyph_count(), chars.len() * 3);
    let names: Vec<&str> = sheet.families().iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, vec![family.as_str()]);
    let metrics = &sheet.families()[0];
    assert_eq!(
        (metrics.units_per_em, metrics.ascender),
        source.face_metrics(face).unwrap()
    );
    assert_eq!(sheet.styles(), vec![REGULAR, BOLD, TALL_BOLD]);

    let bytes = sheet.to_bytes().to_vec();
    let parsed = GlyphSheet::parse(SheetBytes::new(bytes.clone())).unwrap();
    assert_eq!(parsed.glyph_count(), sheet.glyph_count());
    assert_eq!(parsed.byte_len(), bytes.len());
    assert!(
        GlyphSheet::parse(SheetBytes::new(bytes[..bytes.len() - 1].to_vec())).is_err(),
        "truncated sheets are rejected"
    );
    assert!(
        GlyphSheet::parse(SheetBytes::new(b"nope".as_slice())).is_err(),
        "foreign blobs are rejected"
    );
    let families: Vec<&str> = parsed.families().iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(families, vec![family.as_str()], "families round-trip with metrics");
    assert!(parsed.lookup(&family, REGULAR, '地').is_some());
    assert!(parsed.lookup(&family, TALL_BOLD, '地').is_some());
    assert!(
        parsed
            .lookup(
                &family,
                SheetStyle {
                    sx: 27,
                    sy: 27,
                    bold: true
                },
                '地'
            )
            .is_none(),
        "exact sx/sy match"
    );
    assert!(parsed.lookup("Other Family", REGULAR, '地').is_none());
    assert!(parsed.lookup(&family, REGULAR, '市').is_none());

    let mut rasterizer = Rasterizer::new();
    for (sheet_style, expected_style) in [(BOLD, BOLD), (TALL_BOLD, TALL_BOLD)] {
        for &ch in &chars {
            let mut params = RasterParams::new(expected_style.sx, expected_style.sy);
            params.bold = expected_style.bold;
            let expected = rasterizer.rasterize(&source, face, ch, params).unwrap();
            let actual = parsed.lookup(&family, sheet_style, ch).unwrap();
            assert_eq!(
                (
                    actual.width,
                    actual.height,
                    actual.bearing_x,
                    actual.bearing_y,
                    actual.advance
                ),
                (
                    expected.width,
                    expected.height,
                    expected.bearing_x,
                    expected.bearing_y,
                    expected.advance
                )
            );
            assert_eq!(actual.coverage, expected.coverage, "{ch} {sheet_style:?}");
        }
    }
}

#[test]
fn sheet_falls_back_across_families_within_a_style() {
    let opposans = FontSource::from_bytes(repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec()).unwrap();
    let misans = FontSource::from_bytes(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()).unwrap();
    let sans = opposans.catalog()[0].clone();
    let mi = misans.catalog()[0].clone();
    let mut builder = GlyphSheetBuilder::new();
    let sans_group = builder.group(&opposans, sans.face, REGULAR).unwrap();
    let mi_group = builder.group(&misans, mi.face, REGULAR).unwrap();
    for (source, group) in [(&opposans, sans_group), (&misans, mi_group)] {
        for ch in ['地', 'あ'] {
            builder.add(source, group, ch);
        }
    }
    let sheet = builder.finish();
    assert!(
        sheet.lookup(&sans.name, REGULAR, 'あ').is_none(),
        "OPPO Sans carries no kana"
    );
    let (family, kana) = sheet.lookup_any_family(&sans.name, REGULAR, 'あ').unwrap();
    assert_eq!(family, mi.name, "kana fall through to the family that has them");
    assert_eq!(kana.coverage, sheet.lookup(&mi.name, REGULAR, 'あ').unwrap().coverage);
    let (family, hanzi) = sheet.lookup_any_family(&sans.name, REGULAR, '地').unwrap();
    assert_eq!(family, sans.name, "the requested family wins when it has the glyph");
    assert_eq!(
        hanzi.coverage,
        sheet.lookup(&sans.name, REGULAR, '地').unwrap().coverage
    );
    let (family, _) = sheet.lookup_any_family("Unknown Family", REGULAR, 'あ').unwrap();
    assert_eq!(
        family, mi.name,
        "families missing from the sheet borrow from any baked family"
    );
    assert!(
        sheet.lookup_any_family(&sans.name, BOLD, '地').is_none(),
        "styles never fall back"
    );
}

#[test]
fn renderer_with_sheet_skips_rasterization_and_composes_identically() {
    let fonts = source();
    let face = fonts.catalog()[0].face;
    let chars = ['地', '獄', '変', '態', '峰', '不', '二', '子'];
    let sheet_style = SheetStyle {
        sx: 26,
        sy: 27,
        bold: true,
    };
    let mut builder = GlyphSheetBuilder::new();
    let group = builder.group(&fonts, face, sheet_style).unwrap();
    for &ch in &chars {
        builder.add(&fonts, group, ch);
    }
    let sheet = Arc::new(builder.finish());

    for antialias in [true, false] {
        let text_style = style(&fonts, sheet_style, antialias);
        let mut plain = FontRenderer::new(source(), CacheLimits::default());
        let mut with_sheet = FontRenderer::new(source(), CacheLimits::default());
        with_sheet.set_sheet(Some(Arc::clone(&sheet)));
        let key = GlyphKey::from_style('地', &text_style);
        assert!(with_sheet.has_glyph(&key), "sheet glyphs count as available");
        assert!(!plain.has_glyph(&key), "no store or cache yet");
        for &ch in &chars {
            let expected = plain.render_glyph(ch, &text_style, StylePolicy::Reference).unwrap();
            let actual = with_sheet
                .render_glyph(ch, &text_style, StylePolicy::Reference)
                .unwrap();
            assert_eq!(&*actual, &*expected, "{ch} antialias={antialias}");
        }
        assert_eq!(plain.rasterizations(), chars.len() as u64);
        assert_eq!(with_sheet.rasterizations(), 0, "sheet glyphs never reach FreeType");
        assert_eq!(with_sheet.sheet_hits(), chars.len() as u64);
        let italic_style = TextStyle {
            italic: yu_font::style::Italic::Synthetic { degrees: 12.0 },
            ..text_style
        };
        let sheared = with_sheet
            .render_glyph('地', &italic_style, StylePolicy::Reference)
            .unwrap();
        let expected_sheared = plain.render_glyph('地', &italic_style, StylePolicy::Reference).unwrap();
        assert_eq!(
            &*sheared, &*expected_sheared,
            "italic glyphs fall back to the rasterizer"
        );
    }
}

#[test]
fn sheet_families_join_the_catalog_and_rasterize_through_the_embedded_face() {
    let misans = FontSource::from_bytes(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()).unwrap();
    let opposans = FontSource::from_bytes(repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec()).unwrap();
    let sans = opposans.catalog()[0].clone();
    let misans_face = misans.find_family("MiSans VF").unwrap();
    assert!(misans.find_family(&sans.name).is_none());
    let mut builder = GlyphSheetBuilder::new();
    let group = builder.group(&opposans, sans.face, REGULAR).unwrap();
    assert!(builder.add(&opposans, group, '地'));
    assert!(!builder.add(&opposans, group, 'あ'), "OPPO Sans has no kana to bake");
    let sheet = builder.finish();
    assert_eq!(sheet.families().len(), 1);

    let mut renderer = FontRenderer::new(misans, CacheLimits::default());
    renderer.set_sheet(Some(Arc::new(sheet)));
    renderer.set_sheet(renderer.sheet().cloned());
    let source = renderer.source();
    let families: Vec<&str> = source.catalog().iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(
        families,
        ["MiSans VF", sans.name.as_str()],
        "registration is idempotent"
    );
    assert_eq!(source.len(), 2, "one TTF face plus one sheet proxy");
    let proxy = source.find_family(&sans.name).unwrap();
    assert_ne!(proxy, misans_face);
    assert_eq!(
        source.default_face().unwrap(),
        misans_face,
        "the default face stays the TTF family"
    );
    let (units_per_em, ascender) = opposans.face_metrics(sans.face).unwrap();
    assert_eq!(
        source.ascent_px(proxy, 24).unwrap(),
        f32::from(ascender) * 24.0 / f32::from(units_per_em),
        "sheet families keep their own ascent"
    );

    let mut sheet_style = style(source, REGULAR, true);
    sheet_style.face = proxy;
    assert!(renderer.has_glyph(&GlyphKey::from_style('地', &sheet_style)));
    assert!(
        !renderer.has_glyph(&GlyphKey::from_style('あ', &sheet_style)),
        "unbaked glyphs are left to the rasterizer"
    );
    let kanji = renderer
        .render_glyph('地', &sheet_style, StylePolicy::Reference)
        .unwrap();
    assert_eq!(
        (renderer.sheet_hits(), renderer.rasterizations()),
        (1, 0),
        "baked glyphs skip FreeType"
    );
    let kana = renderer
        .render_glyph('あ', &sheet_style, StylePolicy::Reference)
        .unwrap();
    assert_eq!(
        (renderer.sheet_hits(), renderer.rasterizations()),
        (1, 1),
        "unbaked glyphs rasterize once"
    );
    let mut misans_renderer = FontRenderer::new(
        FontSource::from_bytes(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()).unwrap(),
        CacheLimits::default(),
    );
    let misans_style = style(misans_renderer.source(), REGULAR, true);
    let expected = misans_renderer
        .render_glyph('あ', &misans_style, StylePolicy::Reference)
        .unwrap();
    assert_eq!(&*kana, &*expected, "fallback glyphs are MiSans");
    let direct = misans_renderer
        .render_glyph('地', &misans_style, StylePolicy::Reference)
        .unwrap();
    assert_ne!(&*kanji, &*direct, "baked glyphs keep the OPPO Sans shapes");
}

#[test]
fn sheet_blocks_decompress_lazily_within_the_cache_budget() {
    let source = FontSource::from_bytes(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()).unwrap();
    let face = source.catalog()[0].face;
    let mut builder = GlyphSheetBuilder::new();
    let group = builder.group(&source, face, TALL_BOLD).unwrap();
    let chars: Vec<char> = (0x4e00..0x4e00 + 400).filter_map(char::from_u32).collect();
    for &ch in &chars {
        builder.add(&source, group, ch);
    }
    let sheet = builder.finish();
    let bytes = sheet.to_bytes().to_vec();
    let summary = GlyphSheet::peek(&bytes).unwrap();
    assert!(
        summary.blocks >= 3,
        "400 bold kanji span several blocks: {}",
        summary.blocks
    );
    assert!(summary.byte_len < 400 * 26 * 27, "blocks are zlib compressed");
    assert!(
        summary.index_bytes < bytes.len(),
        "index precedes the compressed payload"
    );

    let sheet = GlyphSheet::with_block_budget(SheetBytes::new(bytes.clone()), 2 * 1024).unwrap();
    assert_eq!(sheet.block_cache_bytes(), 0, "nothing is decompressed at parse time");
    assert!(sheet.lookup("MiSans VF", TALL_BOLD, chars[0]).is_some());
    assert_eq!(
        sheet.block_decompressions(),
        1,
        "the first touch decompresses one block"
    );
    let first_block_bytes = sheet.block_cache_bytes();
    assert!(
        sheet.contains("MiSans VF", TALL_BOLD, chars[399]),
        "presence checks never decompress"
    );
    assert_eq!(sheet.block_decompressions(), 1);
    assert!(sheet.lookup("MiSans VF", TALL_BOLD, chars[399]).is_some());
    assert_eq!(sheet.block_decompressions(), 2, "a far glyph lands in another block");
    assert!(
        sheet.block_cache_bytes() <= 2 * 1024 + first_block_bytes,
        "the cache stays within one block over the 2 KiB budget: {}",
        sheet.block_cache_bytes()
    );
    assert!(sheet.lookup("MiSans VF", TALL_BOLD, chars[0]).is_some());
    assert_eq!(
        sheet.block_decompressions(),
        3,
        "the evicted block is decompressed again"
    );
    let reparse = GlyphSheet::parse(SheetBytes::new(bytes)).unwrap();
    for &ch in &chars {
        assert_eq!(
            reparse.lookup("MiSans VF", TALL_BOLD, ch).unwrap().coverage,
            sheet.lookup("MiSans VF", TALL_BOLD, ch).unwrap().coverage,
            "eviction never changes pixels"
        );
    }
}

#[test]
fn glyph_masks_are_offered_only_for_plain_tints() {
    let fonts = source();
    let mut renderer = FontRenderer::new(fonts, CacheLimits::default());
    let plain = style(renderer.source(), REGULAR, true);
    let (coverage, tint) = renderer.render_glyph_mask('地', &plain).unwrap().unwrap();
    assert_eq!(tint, plain.color);
    let composed = renderer.render_glyph('地', &plain, StylePolicy::Reference).unwrap();
    assert_eq!((coverage.width, coverage.height), (composed.width, composed.height));
    for (i, px) in composed.rgba.chunks_exact(4).enumerate() {
        let a = coverage.coverage[i];
        let rgb = if a == 0 { [0, 0, 0] } else { [tint.r, tint.g, tint.b] };
        assert_eq!(px, [rgb[0], rgb[1], rgb[2], a], "pixel {i}");
    }
    let mut shadowed = plain;
    shadowed.shadow = Some(yu_font::Shadow {
        dx: 1,
        dy: 1,
        color: yu_font::Rgb::BLACK,
        blur: 0,
        include_outline: false,
    });
    assert!(renderer.render_glyph_mask('地', &shadowed).unwrap().is_none());
    let mut gradient = plain;
    gradient.color2 = yu_font::Rgb::BLACK;
    assert!(renderer.render_glyph_mask('地', &gradient).unwrap().is_none());
    let mut rotated = plain;
    rotated.rotation = yu_font::style::Rotation::QuarterClockwise;
    assert!(renderer.render_glyph_mask('地', &rotated).unwrap().is_none());
}
