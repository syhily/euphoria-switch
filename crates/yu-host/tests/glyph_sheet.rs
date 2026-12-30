#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use yu_font::GlyphSheet;
use yu_font::GlyphSheetBuilder;
use yu_font::SheetBytes;
use yu_font::SheetStyle;
use yu_font::source::FontSource;
use yu_host::EngineFactoryConfig;
use yu_model::value::Value;
use yu_test_support::repo_bytes;

fn sheet_for(font: &[u8], size: u16, text: &str) -> Vec<u8> {
    let source = FontSource::from_bytes(font.to_vec()).unwrap();
    let face = source.catalog()[0].face;
    let mut builder = GlyphSheetBuilder::new();
    let group = builder.group(&source, face, SheetStyle::square(size, false)).unwrap();
    let mut rasterized = 0usize;
    for ch in text.chars() {
        if builder.add(&source, group, ch) {
            rasterized += 1;
        }
    }
    assert!(rasterized >= 4, "sheet rasterizes {rasterized} glyphs");
    builder.finish().to_bytes().to_vec()
}

#[test]
fn engine_boots_with_an_embedded_glyph_sheet() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let fixture = root.join(format!("target/glyph-sheet-boot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&fixture);
    std::fs::create_dir_all(&fixture).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&fixture).unwrap();

    let opposans = repo_bytes!("/localization/fonts/OPPOSans.ttf");
    let bytes = sheet_for(opposans, 20, "Euphoria地獄変態");
    assert!(GlyphSheet::parse(SheetBytes::new(bytes.clone())).is_ok());

    let Ok(gpu_context) = yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default()) else {
        eprintln!("skipping: GPU adapter unavailable");
        return;
    };
    let config = EngineFactoryConfig {
        font_bytes: vec![Arc::new(opposans.to_vec())],
        gpu_context: Some(gpu_context),
        glyph_sheet: Some(SheetBytes::new(bytes)),
        ..Default::default()
    };
    let saves = fixture.join("save");
    let mut engine = yu_host::create_engine_configured(
        &fixture,
        &saves,
        yu_model::clock::HostLocalTime::new(2026, 12, 30, 12, 0, 0, 0),
        &config,
    )
    .unwrap();
    assert_eq!(
        engine.wgpu_renderer_mut().unwrap().text_composer().glyph_sheet_groups(),
        1,
        "the sheet reaches the composer"
    );
    let frame = engine.tick_realtime().unwrap();
    assert!(frame.report.rendered);
    let _ = std::fs::remove_dir_all(&fixture);
}

fn three_family_sheet() -> SheetBytes {
    let style = SheetStyle {
        sx: 26,
        sy: 27,
        bold: true,
    };
    let mut builder = GlyphSheetBuilder::new();
    for bytes in [
        repo_bytes!("/localization/fonts/OPPOSans.ttf").as_slice(),
        repo_bytes!("/localization/fonts/OPPOSerif.ttf").as_slice(),
        repo_bytes!("/localization/fonts/MiSans.ttf").as_slice(),
    ] {
        let source = FontSource::from_bytes(bytes.to_vec()).unwrap();
        let group = builder.group(&source, source.catalog()[0].face, style).unwrap();
        for ch in "地獄変態Euphoriaあ".chars() {
            builder.add(&source, group, ch);
        }
    }
    SheetBytes::new(builder.finish().to_bytes().to_vec())
}

fn cp932(text: &str) -> Vec<u8> {
    yu_format::codec::encode(text, b"fontlist").unwrap()
}

#[test]
fn sheet_only_families_drive_the_in_game_font_list_with_misans_as_the_only_ttf() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let game = yu_test_support::game_root(&root);
    if !game.join("pac/bn.ypf").is_file() {
        eprintln!("skipping: game/pac not present");
        return;
    }
    let saves = root.join(format!("target/glyph-sheet-families-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&saves);
    std::fs::create_dir_all(&saves).unwrap();
    let Ok(gpu_context) = yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default()) else {
        eprintln!("skipping: GPU adapter unavailable");
        return;
    };
    let config = EngineFactoryConfig {
        font_bytes: vec![Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec())],
        glyph_sheet: Some(three_family_sheet()),
        gpu_context: Some(gpu_context),
        ..Default::default()
    };
    let mut engine = yu_host::create_engine_configured(
        &game,
        &saves,
        yu_model::clock::HostLocalTime::new(2026, 12, 30, 12, 0, 0, 0),
        &config,
    )
    .unwrap();
    engine.tick().unwrap();

    let table = &engine.vm.as_ref().unwrap().tables().boot.yscm;
    let cmd = table.commands.iter().find(|c| &*c.name == "FONTINFO").unwrap();
    let slot = |name: &str| cmd.params.iter().position(|p| p.name == name).unwrap() as u8;
    let (name_slot, num_slot, no_slot) = (slot("NAME"), slot("NUM"), slot("NO"));
    let query = |engine: &mut yu_engine::engine::Engine, args: &[yu_model::event::ArgValue]| {
        engine
            .gfx_state()
            .unwrap()
            .query_info_with("FONTINFO", args, None)
            .unwrap()
    };
    let Value::Int(num) = query(&mut engine, &[yu_model::event::ArgValue::new(num_slot, Value::Int(1))]) else {
        panic!("FONTINFO[NUM] must return an integer");
    };
    assert_eq!(num, 3, "OPPO Sans, OPPO Serif and MiSans come from the sheet");
    let mut names = Vec::new();
    for no in 1..=num {
        let Value::Str(name) = query(
            &mut engine,
            &[
                yu_model::event::ArgValue::new(no_slot, Value::Int(no)),
                yu_model::event::ArgValue::new(name_slot, Value::Int(1)),
            ],
        ) else {
            panic!("FONTINFO[NAME] must return a string");
        };
        names.push(yu_format::codec::decode_lossy(&name).0.into_iter().collect::<String>());
    }
    assert_eq!(
        names,
        ["MiSans VF", "OPPO Sans 4.0", "OPPO Serif SC"],
        "catalog order is alphabetical"
    );
    let Value::Str(default) = query(&mut engine, &[yu_model::event::ArgValue::new(name_slot, Value::Int(1))]) else {
        panic!("FONTINFO[NAME] must return a string");
    };
    assert_eq!(default, cp932("OPPO Sans 4.0"), "the default stays OPPO Sans 4.0");

    let source = engine
        .wgpu_renderer_mut()
        .unwrap()
        .text_composer()
        .renderer
        .as_ref()
        .unwrap()
        .source();
    assert_eq!(source.len(), 3, "MiSans plus one proxy face per sheet-only family");
    let families: Vec<&str> = source.catalog().iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(families, ["MiSans VF", "OPPO Sans 4.0", "OPPO Serif SC"]);
    let _ = std::fs::remove_dir_all(&saves);
}
