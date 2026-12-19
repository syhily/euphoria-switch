use crate::boot;

#[test]
#[ignore = "requires local game data and a GPU adapter"]
fn capped_boot_matches_interpreter_at_every_yield() {
    let trace = |case, unfused| {
        let (_saves, mut engine) = boot(case);
        engine.set_unfused(unfused);
        engine.set_pump_cap(Some(200_000));
        let mut frames = Vec::new();
        for _ in 0..32 {
            engine.tick().unwrap();
            frames.push((
                engine.last_report().commands,
                engine.task_positions(),
                engine.command_hits().unwrap_or(&[]).to_vec(),
            ));
        }
        assert!(engine.script_errors().is_empty());
        assert_eq!(engine.aot_stats().native_blocks, 0);
        frames
    };
    let expected = trace("budget-reference", true);
    assert!(expected.iter().any(|frame| frame.0 >= 200_000));
    for (i, (actual, reference)) in trace("budget", false).into_iter().zip(expected).enumerate() {
        assert_eq!(actual.0, reference.0, "frame {i} scheduled commands");
        assert!(actual.1 == reference.1, "frame {i} task positions");
        if actual.2 != reference.2 {
            let diff: Vec<_> = actual
                .2
                .iter()
                .zip(&reference.2)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .take(12)
                .collect();
            panic!(
                "frame {i} opcode hits {diff:?} lengths {} / {}",
                actual.2.len(),
                reference.2.len()
            );
        }
    }
}

#[test]
#[ignore = "requires local game data, native AOT and a GPU adapter"]
fn native_profile_preserves_boot_and_accounts_for_each_interval() {
    let trace = |case, enabled, cap| {
        let (_saves, mut engine) = boot(case);
        engine.set_pump_cap(cap);
        if enabled {
            engine.set_native_profile(true);
            engine.enable_graphics_profile();
        }
        let mut frames = Vec::new();
        for _ in 0..32 {
            let before = engine.aot_stats();
            let prior_frame = engine.last_report().frame;
            engine.tick().unwrap();
            let after = engine.aot_stats();
            frames.push((
                engine.last_report().commands,
                engine.task_positions(),
                engine.command_hits().unwrap_or(&[]).to_vec(),
                after,
            ));
            let report = engine.last_report();
            assert_eq!(report.graphics_host.is_some(), enabled);
            assert_eq!(report.pump_profile.is_some(), enabled);
            if let Some(pump) = &report.pump_profile {
                assert_eq!(pump.scheduler.wait_checks, pump.tasks_stepped + pump.scheduler.blocked);
                assert!(u64::from(pump.logical_frames) >= report.frame - prior_frame);
                assert!(pump.scheduler.bursts >= pump.tasks_stepped);
                assert!(
                    (pump.scheduler.wait_check + pump.scheduler.execution).as_secs_f64() * 1000.0
                        <= report.pump_ms + 1e-6
                );
                if let Some(sound) = &pump.sound {
                    assert_eq!(sound["advance"].calls, 1);
                }
            }
            if let Some(profile) = &report.graphics_host {
                assert_eq!(profile["frame_start"].calls, report.frame - prior_frame);
                assert_eq!(profile["frame_end"].calls, report.frame - prior_frame);
                for (&name, v) in profile.iter() {
                    assert!(v.calls > 0);
                    if name != "numbered_cg" {
                        assert_eq!(v.calls, v.items);
                    }
                }
                assert!(
                    profile.values().map(|v| v.elapsed.as_secs_f64()).sum::<f64>() * 1000.0 <= report.pump_ms + 1e-6
                );
            }
            let sample = engine.take_native_profile();
            assert_eq!(sample.is_some(), enabled);
            if let Some(profile) = sample {
                let blocks = after.native_blocks - before.native_blocks;
                let chains = after.native_chains - before.native_chains;
                assert_eq!(profile.blocks.values().sum::<u64>(), blocks);
                assert_eq!(profile.edges.values().sum::<u64>(), blocks - chains);
                assert_eq!(profile.exits.values().sum::<u64>(), chains);
                assert_eq!(profile.lengths.values().sum::<u64>(), chains);
                assert_eq!(
                    profile.lengths.iter().map(|(n, hits)| *n as u64 * hits).sum::<u64>(),
                    blocks
                );
                if cap.is_some() && engine.last_report().commands > 0 {
                    assert!(profile.capped_bursts > 0);
                }
            }
        }
        assert!(engine.script_errors().is_empty());
        let stats = engine.aot_stats();
        assert_eq!(stats.native_blocks > 0, cap.is_none());
        assert_eq!(stats.native_direct > 0, cap.is_none());
        assert_eq!(stats.native_indirect > 0, cap.is_none());
        assert_eq!(
            stats.native_indirect + stats.native_direct,
            stats.native_blocks + stats.native_guards
        );
        frames
    };
    for cap in [None, Some(200_000)] {
        let reference = trace("native-off", false, cap);
        let actual = trace("native-on", true, cap);
        for (i, (a, b)) in actual.iter().zip(reference).enumerate() {
            assert!(a == &b, "native profile changed execution at frame {i}, cap={cap:?}");
        }
    }
}
