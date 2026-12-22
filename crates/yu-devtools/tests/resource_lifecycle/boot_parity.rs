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
            frames.push((engine.last_report().commands, engine.task_positions()));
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
    }
}
