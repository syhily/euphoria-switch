use super::Peak;
use super::check_window;
use super::memory_summary;
use super::sample;
use super::start_story;

#[test]
#[ignore = "requires local game data, AOT, a GPU adapter and ps"]
fn settings_cycles() {
    let (_saves, mut e) = start_story("settings");
    let mut warm = Peak::default();
    assert!(
        e.call_task_at_label("es.IDBtnTask", b"ES.GAMEMAIN.BTN.MENU.ON")
            .unwrap()
    );
    warm.tick(&mut e, 90);
    sample(&e, 0, false);
    let profile = std::env::var("YU_PROFILE_RSS").as_deref() == Ok("1");
    let cycles = if profile { 60 } else { 20 };
    let mut exits = Vec::with_capacity(cycles);
    for cycle in 1..=cycles {
        let mut peak = Peak::default();
        assert!(e.call_task_at_label("es.IDBtnTask", b"ES.MENU.BTN.CONFIG.ON").unwrap());
        peak.tick(&mut e, 120);
        sample(&e, cycle, true);
        assert!(e.call_task_at_label("es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON").unwrap());
        peak.tick(&mut e, 90);
        exits.push(sample(&e, cycle, false));
        if profile && matches!(cycle, 6 | 20 | 40 | 60) {
            memory_summary(cycle);
        }
        eprintln!("cycle={cycle} {peak:?}");
        if cycle > 1 {
            assert!(
                peak.created == 0 || peak.reused > 0,
                "settings reopened without surface reuse: {peak:?}"
            );
        }
    }
    check_window(&exits[..20]);
    if exits.len() > 20 {
        check_window(&exits);
    }
}
