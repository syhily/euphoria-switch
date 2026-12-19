use yu_engine::engine::Engine;

use crate::boot;
use crate::ticks;

#[test]
#[ignore = "requires local game data"]
fn minus_escape_toggles_the_emergency_screen() {
    use yu_gfx::layer::LayerId;
    use yu_model::value::Value;
    use yu_model::value::VarRef;
    use yu_model::value::VarSpace;

    let esc_mode = VarRef::new(VarSpace::At, 0x0474);
    let (_saves, mut e) = boot("emergency-escape");
    ticks(&mut e, 540);
    assert_eq!(
        e.read_variable(esc_mode, &[115, 17]).unwrap().unwrap(),
        Value::Int(0),
        "the shipped ESC mode is 0 (minimise to the task tray)"
    );
    assert!(yu_host::enable_emergency_escape(&mut e));
    assert_eq!(
        e.read_variable(esc_mode, &[115, 17]).unwrap().unwrap(),
        Value::Int(1),
        "the Switch maps the tray-minimise ESC mode to the dummy screen"
    );
    e.set_cursor(820, 405);
    for _ in 0..53 {
        ticks(&mut e, 2);
        e.set_input("MOUSE_L", true);
        ticks(&mut e, 1);
        e.set_input("MOUSE_L", false);
        ticks(&mut e, 7);
    }
    ticks(&mut e, 60);
    let camouflage = LayerId::new(b":/W0/CAMOUFLAGE");
    let base = LayerId::new(b":/W0/CAMOUFLAGE_BASE");
    let press = |e: &mut Engine| {
        e.set_input("KEY_ESC", true);
        ticks(e, 2);
        e.set_input("KEY_ESC", false);
        ticks(e, 5);
    };
    assert!(e.gfx_state().unwrap().layer(&camouflage).is_none());
    press(&mut e);
    {
        let gfx = e.gfx_state().unwrap();
        assert!(gfx.layer(&camouflage).is_some(), "ESC opens the camouflage screen");
        assert!(gfx.layer(&base).is_some(), "the black base layer is created");
    }
    press(&mut e);
    {
        let gfx = e.gfx_state().unwrap();
        assert!(gfx.layer(&camouflage).is_none(), "a second ESC closes the screen");
        assert!(gfx.layer(&base).is_none());
    }
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}
