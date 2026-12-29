#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use yu_engine::engine::FontChoice;
use yu_engine::engine::preferred_host_font_choice;
use yu_host::EngineFactoryConfig;
use yu_model::value::Value;
use yu_test_support::repo_bytes;

fn host_fonts() -> Vec<Arc<Vec<u8>>> {
    vec![
        Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()),
        Arc::new(repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec()),
        Arc::new(repo_bytes!("/localization/fonts/OPPOSerif.ttf").to_vec()),
    ]
}

fn cp932(text: &str) -> Vec<u8> {
    yu_format::codec::encode(text, b"test").unwrap()
}

#[test]
fn preferred_host_font_choice_picks_opposans() {
    let fonts = host_fonts();
    assert_eq!(preferred_host_font_choice(&fonts), FontChoice::HostFont(1));

    let reordered = vec![fonts[2].clone(), fonts[0].clone(), fonts[1].clone()];
    assert_eq!(preferred_host_font_choice(&reordered), FontChoice::HostFont(2));
    assert_eq!(preferred_host_font_choice(&[]), FontChoice::Script);
}

#[test]
fn default_fontinfo_name_matches_opposans() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let game = yu_test_support::game_root(&root);
    if !game.join("pac/bn.ypf").is_file() {
        eprintln!("skipping: game/pac not present");
        return;
    }
    let saves = root.join(format!("target/font-default-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&saves);
    std::fs::create_dir_all(&saves).unwrap();

    let Ok(gpu_context) = yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default()) else {
        eprintln!("skipping: GPU adapter unavailable");
        return;
    };
    let config = EngineFactoryConfig {
        font_bytes: host_fonts(),
        prefetch_mb: Some(64),
        asset_cache_mb: Some(128),
        yusub: None,
        gpu_context: Some(gpu_context),
        host_fonts_only: true,
        ..Default::default()
    };
    let mut engine = yu_host::create_engine_configured(
        &game,
        &saves,
        yu_model::clock::HostLocalTime::new(2026, 12, 22, 12, 0, 0, 0),
        &config,
    )
    .unwrap();
    engine.tick().unwrap();

    let fontinfo_name_slot = {
        let table = &engine.vm.as_ref().unwrap().tables().boot.yscm;
        let cmd = table.commands.iter().find(|c| &*c.name == "FONTINFO").unwrap();
        cmd.params.iter().position(|p| p.name == "NAME").unwrap() as u8
    };
    let font_name = engine
        .gfx_state()
        .unwrap()
        .query_info_with(
            "FONTINFO",
            &[yu_model::event::ArgValue::new(fontinfo_name_slot, Value::Int(1))],
            None,
        )
        .unwrap();
    assert_eq!(font_name, Value::Str(cp932("OPPO Sans 4.0")));

    let fontinfo_num_slot = {
        let table = &engine.vm.as_ref().unwrap().tables().boot.yscm;
        let cmd = table.commands.iter().find(|c| &*c.name == "FONTINFO").unwrap();
        cmd.params.iter().position(|p| p.name == "NUM").unwrap() as u8
    };
    let no_slot = {
        let table = &engine.vm.as_ref().unwrap().tables().boot.yscm;
        let cmd = table.commands.iter().find(|c| &*c.name == "FONTINFO").unwrap();
        cmd.params.iter().position(|p| p.name == "NO").unwrap() as u8
    };
    let Value::Int(num) = engine
        .gfx_state()
        .unwrap()
        .query_info_with(
            "FONTINFO",
            &[yu_model::event::ArgValue::new(fontinfo_num_slot, Value::Int(1))],
            None,
        )
        .unwrap()
    else {
        panic!("FONTINFO[NUM] must return an integer");
    };
    assert!(num >= 1, "font list must not be empty");
    let mut found_default = false;
    for i in 1..=num {
        let name = engine
            .gfx_state()
            .unwrap()
            .query_info_with(
                "FONTINFO",
                &[
                    yu_model::event::ArgValue::new(no_slot, Value::Int(i)),
                    yu_model::event::ArgValue::new(fontinfo_name_slot, Value::Int(1)),
                ],
                None,
            )
            .unwrap();
        if name == Value::Str(cp932("OPPO Sans 4.0")) {
            found_default = true;
        }
    }
    assert!(
        found_default,
        "OPPO Sans 4.0 must be present in FONTINFO[NAME NO=...] for script font matching"
    );

    let _ = std::fs::remove_dir_all(&saves);
}
