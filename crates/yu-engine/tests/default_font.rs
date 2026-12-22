#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use yu_engine::engine::FontChoice;
use yu_engine::engine::preferred_host_font_choice;
use yu_engine::project::Project;
use yu_format::Codec;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_test_support::repo_bytes;
use yu_vm::BootConfig;
use yu_vm::Vm;

fn host_fonts() -> Vec<Arc<Vec<u8>>> {
    vec![
        Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()),
        Arc::new(repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec()),
        Arc::new(repo_bytes!("/localization/fonts/OPPOSerif.ttf").to_vec()),
    ]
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
fn real_game_script_default_font_literal_maps_to_host_family() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let game = yu_test_support::game_root(&root);
    if !game.join("pac/bn.ypf").is_file() {
        eprintln!("skipping: game/pac not present");
        return;
    }
    let project = Project::discover(&game, None).unwrap();
    let key = project.resolve_script_key(Some(yu_engine::SCRIPT_KEY)).unwrap().bytes;

    let run = |alias: bool| -> String {
        let cfg = BootConfig {
            entry_label: "ES.GAMEMAIN.DEFINE".to_string(),
            script_key: key,
            yscf_lenient: true,
            ..BootConfig::default()
        };
        let mut vm = Vm::boot(project.open_source().unwrap(), cfg).expect("boot vm 129");
        if alias {
            let count = vm
                .apply_default_font_aliases("OPPO Sans 4.0", &["ＭＳ ゴシック"])
                .unwrap();
            assert_eq!(count, 8, "all 8 real script font-name literal sites must be mapped");
        }
        let timeline = yu_model::input::InputTimeline::default();
        vm.tick(&timeline);
        let bytes = vm
            .store()
            .read_str(VarRef::new(VarSpace::Dollar, 0x472), &[36, 11])
            .unwrap()
            .unwrap();
        Codec::Cp932.decode_lossy(bytes).0.into_iter().collect()
    };

    assert_eq!(run(false), "ＭＳ ゴシック");
    assert_eq!(run(true), "OPPO Sans 4.0");
}
