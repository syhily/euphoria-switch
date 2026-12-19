use settings_cycles_tests::Peak;
use settings_cycles_tests::check_window;
use settings_cycles_tests::memory_summary;
use settings_cycles_tests::resources;
use settings_cycles_tests::start_story;
use settings_cycles_tests::visible;
use yu_engine::engine::Engine;

use super::*;

impl Peak {
    pub fn click(&mut self, e: &mut Engine, x: i64, y: i64, wait: usize) {
        e.set_cursor(x, y);
        self.tick(e, 2);
        e.set_input("MOUSE_L", true);
        self.tick(e, 1);
        e.set_input("MOUSE_L", false);
        self.tick(e, wait);
    }

    pub fn call(&mut self, e: &mut Engine, label: &[u8], frames: usize) {
        assert!(e.call_task_at_label("es.IDBtnTask", label).unwrap());
        self.tick(e, frames);
    }
}

fn scenario(e: &Engine) -> (u32, u32) {
    e.task_positions()
        .into_iter()
        .find(|(name, _, _)| name == "es.ScenarioScript")
        .map(|(_, s, p)| (s, p))
        .expect("live scenario")
}

fn expect_page(e: &Engine, expected: &str) {
    let pages = ["GAMEMAIN", "MENU", "SAVE", "SAVECONF", "LOAD", "LOADCONF", "CGMODE"];
    let active: Vec<_> = pages
        .into_iter()
        .filter(|key| visible(e, &format!("ES.{key}.")) > 0)
        .collect();
    assert_eq!(active, [expected], "frame {}", e.last_report().frame);
}

#[test]
#[ignore = "requires local game data, AOT, a GPU adapter and ps"]
fn save_load_gallery_cycles() {
    let (saves, mut e) = start_story("gallery");
    let slot = saves.0.join("save00001.sd");
    let saved = scenario(&e);
    let text = e.debug_text_state().unwrap();
    assert!(!text.0.is_empty());
    expect_page(&e, "GAMEMAIN");
    resources(&e, 0, "story");
    let profile = std::env::var("YU_PROFILE_RSS").as_deref() == Ok("1");
    let mut exits = Vec::with_capacity(20);
    for cycle in 1..=20 {
        let mut peak = Peak::default();
        peak.call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON", 90);
        expect_page(&e, "MENU");
        peak.call(&mut e, b"ES.MENU.BTN.SAVE.ON", 90);
        expect_page(&e, "SAVE");
        let writes = e.save_snapshot().unwrap().save_calls;
        peak.click(&mut e, 130, 190, 52);
        if cycle > 1 {
            expect_page(&e, "SAVECONF");
            peak.click(&mut e, 410, 382, 127);
        } else {
            peak.tick(&mut e, 75);
        }
        expect_page(&e, "SAVE");
        assert!(slot.is_file() && e.save_snapshot().unwrap().save_calls > writes);
        resources(&e, cycle, "saved");
        peak.call(&mut e, b"ES.SAVE.BTN.BACK.ON", 90);
        expect_page(&e, "MENU");
        peak.call(&mut e, b"ES.MENU.BTN.BACK.ON", 90);
        expect_page(&e, "GAMEMAIN");
        for _ in 0..12 {
            peak.click(&mut e, 820, 405, 7);
        }
        peak.tick(&mut e, 60);
        assert_ne!(scenario(&e), saved);
        peak.call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON", 90);
        expect_page(&e, "MENU");
        peak.call(&mut e, b"ES.MENU.BTN.LOAD.ON", 90);
        expect_page(&e, "LOAD");
        peak.click(&mut e, 130, 190, 52);
        expect_page(&e, "LOADCONF");
        let reads = e.save_snapshot().unwrap().load_calls;
        peak.click(&mut e, 410, 382, 247);
        expect_page(&e, "GAMEMAIN");
        assert!(e.save_snapshot().unwrap().load_calls > reads);
        assert_eq!(scenario(&e), saved);
        assert!(e.debug_text_state().unwrap() == text);
        resources(&e, cycle, "loaded");
        peak.call(&mut e, b"ES.GAMEMAIN.BTN.CGMODE.ON", 120);
        expect_page(&e, "CGMODE");
        resources(&e, cycle, "gallery");
        peak.call(&mut e, b"ES.CGMODE.BTN.BACK.ON", 90);
        expect_page(&e, "GAMEMAIN");
        assert_eq!(scenario(&e), saved);
        exits.push(resources(&e, cycle, "exit"));
        if profile && matches!(cycle, 6 | 10 | 16 | 20) {
            memory_summary(cycle);
        }
        eprintln!("cycle={cycle} {peak:?}");
    }
    check_window(&exits);
}
