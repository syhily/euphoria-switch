use euphoria_switch::display_flow::DisplayFlow;
use euphoria_switch::horizon::pad::InputSnapshot;
use yu_gfx::LayerId;
use yu_gfx::SurfaceCommandKind;

use crate::suite::instance;
use crate::suite::serial_lock;
use crate::suite::state;

type Phase = Box<dyn FnMut(&mut yu_engine::engine::Engine, &mut DisplayFlow, &mut ChainStats)>;

#[derive(Default)]
struct ChainStats {
    ticks: usize,

    ticks_with_chain: usize,

    longest: usize,

    by_kind: std::collections::BTreeMap<&'static str, usize>,

    commands: usize,
}

fn measure(engine: &yu_engine::engine::Engine, stats: &mut ChainStats) {
    let Some(gfx) = engine.gfx_state() else {
        return;
    };
    let commands = gfx.surfaces.surface_commands();
    stats.ticks += 1;
    stats.commands += commands.len();
    let mut run: std::collections::BTreeMap<LayerId, (usize, &'static str)> = Default::default();
    let mut tick_longest = 0;
    for command in &commands {
        let kind = command.op.kind();
        if matches!(kind, SurfaceCommandKind::Paint | SurfaceCommandKind::CatchUp) {
            run.remove(&command.target.layer);
            continue;
        }
        let entry = run
            .entry(command.target.layer.clone())
            .or_insert_with(|| (0, kind.name()));
        entry.0 += 1;
        entry.1 = kind.name();
        tick_longest = tick_longest.max(entry.0);
    }
    for (length, kind) in run.values() {
        if *length >= 2 {
            *stats.by_kind.entry(kind).or_insert(0) += length - 1;
        }
    }
    if tick_longest >= 2 {
        stats.ticks_with_chain += 1;
    }
    stats.longest = stats.longest.max(tick_longest);
}

#[test]
#[ignore = "requires local game data: measures how often non-text commands chain on one layer within a tick"]
fn non_text_command_chains_in_the_real_game_corpus() {
    let _guard = serial_lock();
    state().lock().fence_done_times = u32::MAX;
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let game = yu_test_support::game_root(&repo);
    let save = repo.join(format!("target/yu-chain-burst-{}", std::process::id()));
    std::fs::create_dir(&save).unwrap();
    let ctx = yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions {
        backends: Some(wgpu::Backends::GL),
        instance: Some(instance().into_wgpu()),
        ..Default::default()
    })
    .unwrap();
    let mut engine = euphoria_switch::create_switch_engine(&game, &save, &ctx).unwrap();
    let mut flow = DisplayFlow::new(1280, 720);
    let phases: [(&str, Phase); 3] = [
        (
            "title",
            Box::new(|engine, flow, stats| {
                for _ in 0..600 {
                    step(engine, flow, vec![], stats);
                }
            }),
        ),
        (
            "settings",
            Box::new(|engine, flow, stats| {
                for _ in 0..40 {
                    engine.set_cursor(820, 405);
                    engine.set_input("MOUSE_L", true);
                    for _ in 0..3 {
                        step(engine, flow, vec![], stats);
                    }
                    engine.set_input("MOUSE_L", false);
                    for _ in 0..10 {
                        step(engine, flow, vec![], stats);
                    }
                    if engine
                        .last_frame()
                        .is_some_and(|f| f.layers.iter().any(|l| l.id.display().contains("ES.TITLE.BTN.START")))
                    {
                        break;
                    }
                }
                for _ in 0..120 {
                    step(engine, flow, vec![], stats);
                }
                step(engine, flow, vec![(6, true)], stats);
                step(engine, flow, vec![(6, false)], stats);
                for _ in 0..60 {
                    step(engine, flow, vec![], stats);
                }
                assert_eq!(
                    engine.ui_screen_state().and_then(|s| s.overlay()),
                    Some(yu_vm::screen_state::ScreenKind::Config)
                );
                step(engine, flow, vec![(1, true)], stats);
                step(engine, flow, vec![(1, false)], stats);
                for _ in 0..60 {
                    step(engine, flow, vec![], stats);
                }
                assert_eq!(engine.ui_screen_state().and_then(|s| s.overlay()), None);
            }),
        ),
        (
            "dialogue",
            Box::new(|engine, flow, stats| {
                assert!(yu_host::button::trigger_game_button(engine, b"ES.TITLE.BTN.START"));
                for index in 0..1500 {
                    if index % 30 == 0 {
                        engine.set_cursor(512, 450);
                        engine.set_input("MOUSE_L", true);
                    } else if index % 30 == 3 {
                        engine.set_input("MOUSE_L", false);
                    }
                    step(engine, flow, vec![], stats);
                }
            }),
        ),
    ];
    let audit = |engine: &yu_engine::engine::Engine, label: &str| {
        let offenders = engine
            .wgpu_renderer()
            .map_or_default(|renderer| renderer.audit_bind_groups());
        println!("AUDIT {label}: {} offender(s) {offenders:?}", offenders.len());
    };
    for (label, mut phase) in phases {
        let mut phase_stats = ChainStats::default();
        phase(&mut engine, &mut flow, &mut phase_stats);
        audit(&engine, label);
        let mut kinds: Vec<_> = phase_stats.by_kind.iter().collect();
        kinds.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
        let kinds: Vec<String> = kinds.iter().map(|(kind, count)| format!("{kind}={count}")).collect();
        println!(
            "CHAIN {label}: ticks={} with_chain={} longest={} commands={} chained_by_kind=[{}]",
            phase_stats.ticks,
            phase_stats.ticks_with_chain,
            phase_stats.longest,
            phase_stats.commands,
            kinds.join(" ")
        );
    }
    std::fs::remove_dir_all(&save).unwrap();
}

fn step(
    engine: &mut yu_engine::engine::Engine,
    flow: &mut DisplayFlow,
    buttons: Vec<(u8, bool)>,
    stats: &mut ChainStats,
) {
    flow.apply_snapshot(
        InputSnapshot {
            buttons,
            axes: vec![],
            touch: None,
            touch2: None,
            quit: false,
            suspended: false,
        },
        (1280, 720),
        engine,
    );
    engine.tick().unwrap();
    measure(engine, stats);
}
