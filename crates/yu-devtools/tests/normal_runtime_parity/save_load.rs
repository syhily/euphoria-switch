use super::boot;
use super::call;
use super::click;
use super::ticks;

#[test]
#[ignore = "requires local game data"]
fn normal_runtime_soft_save_load_roundtrip() {
    let (saves, mut e) = boot("save-load");
    ticks(&mut e, 540);
    e.set_cursor(820, 405);
    for _ in 0..53 {
        ticks(&mut e, 2);
        e.set_input("MOUSE_L", true);
        ticks(&mut e, 1);
        e.set_input("MOUSE_L", false);
        ticks(&mut e, 7);
    }
    ticks(&mut e, 60);
    let before_layers = e.gfx_state().unwrap().logical_layer_count();
    assert!(before_layers > 0);
    call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON", 90);
    call(&mut e, b"ES.MENU.BTN.SAVE.ON", 90);
    let saves_before = e.save_snapshot().unwrap().save_calls;
    click(&mut e, 130, 190, 140);
    let slot = saves.0.join("save00001.sd");
    assert!(slot.is_file(), "save slot file was not written");
    assert!(e.save_snapshot().unwrap().save_calls > saves_before);
    call(&mut e, b"ES.SAVE.BTN.BACK.ON", 90);
    call(&mut e, b"ES.MENU.BTN.BACK.ON", 90);
    for _ in 0..6 {
        click(&mut e, 820, 405, 7);
    }
    ticks(&mut e, 60);
    call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON", 90);
    call(&mut e, b"ES.MENU.BTN.LOAD.ON", 90);
    let loads_before = e.save_snapshot().unwrap().load_calls;
    click(&mut e, 130, 190, 55);
    click(&mut e, 410, 382, 260);
    assert!(e.save_snapshot().unwrap().load_calls > loads_before);
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
    let after_layers = e.gfx_state().unwrap().logical_layer_count();
    assert!(after_layers > 0);
    let (resident_bytes, _evicted) = e.texture_cache_bytes();
    assert!(e.textures_cached() > 0 && resident_bytes > 0);
}

#[test]
#[ignore = "requires local game data"]
fn normal_runtime_prefetch_title_settles_without_trace_or_preload() {
    let (saves, mut e) = boot("prefetch-title");
    ticks(&mut e, 540);
    {
        let gfx = e.gfx_state().unwrap();
        assert!(
            gfx.images().is_empty(),
            "deferred image operations remain after title settle: {:?}",
            gfx.images().len()
        );
        assert!(gfx.logical_layer_count() > 0);
    }
    let (resident_bytes, _evicted) = e.texture_cache_bytes();
    assert!(resident_bytes > 0);
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
    call(&mut e, b"ES.TITLE.BTN.CONFIG.ON", 120);
    ticks(&mut e, 60);
    {
        let gfx = e.gfx_state().unwrap();
        assert!(gfx.logical_layer_count() > 0);
        assert!(!gfx.layer_snapshot().is_empty());
    }
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
    let _ = saves;
}
