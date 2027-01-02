#![allow(clippy::unwrap_used)]

use yu_gfx::Viewport;
use yu_gfx::host::GfxHost;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::GraphicsHost;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

const KEYWORDS: &str = "ID ID2 SET SETSTR X Y BNO TEXT";

const OPEN_DOUBLE: &[u8] = &[0x81, 0x67];
const OPEN_CORNER: &[u8] = &[0x81, 0x75];
const COMMA: &[u8] = &[0x81, 0x43];
const COLON: &[u8] = &[0x81, 0x46];
const DASH: &[u8] = &[0x81, 0x5c];

const LAYER: &[u8] = b":/W0/A";

fn table() -> ParamTable {
    let params: Vec<&str> = KEYWORDS.split(' ').collect();
    let command = yu_format::script::yscm::Command {
        name: "CGACT".into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "ID2")),
                kind: 0,
            })
            .collect(),
    };
    ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![command],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

fn build() -> GfxState {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(64, 64)));
    state.create_image(
        &yu_gfx::LayerId::new(LAYER),
        TextureRef::SolidBlack1x1,
        Some(SizeU32 { width: 32, height: 32 }),
    );
    state.text.style.size_x = 24;
    state.text.style.size_y = 24;
    state
}

fn case(text: &[u8]) -> Vec<ArgValue> {
    let slot = |name: &str| {
        table()
            .params("CGACT")
            .unwrap()
            .iter()
            .position(|p| p.name == name)
            .unwrap() as u8
    };
    let arg = |name: &str, value: Value| ArgValue {
        slot: slot(name),
        value,
        reference: None,
        offset: false,
        compound: 0,
    };
    vec![
        arg("ID", Value::Str(LAYER.to_vec())),
        arg("SETSTR", Value::Str(text.to_vec())),
        arg("X", Value::Int(10)),
        arg("Y", Value::Int(20)),
        arg("TEXT", Value::Int(1)),
    ]
}

fn last_draw(state: &GfxState) -> (Vec<u8>, i64, i64, i64, bool) {
    let texts = state
        .text
        .text_draws
        .get(&yu_gfx::LayerId::new(LAYER))
        .expect("text queued");
    let last = texts.draws.back().expect("draw queued");
    (
        last.bytes.clone(),
        last.x,
        last.y,
        last.style.rotation,
        last.style.vertical,
    )
}

fn draw(state: &mut GfxState, text: &[u8]) -> (Vec<u8>, i64, i64, i64, bool) {
    state.on_domain(Domain::Graphics, "CGACT", &case(text), 11, Some(3), Some(9));
    last_draw(state)
}

#[test]
fn horizontal_text_keeps_the_script_bytes_position_and_rotation() {
    let mut state = build();
    assert_eq!(draw(&mut state, OPEN_DOUBLE), (OPEN_DOUBLE.to_vec(), 10, 20, 0, false));
    assert_eq!(draw(&mut state, DASH), (DASH.to_vec(), 10, 20, 0, false));
    assert_eq!(draw(&mut state, COMMA), (COMMA.to_vec(), 10, 20, 0, false));
}

#[test]
fn vertical_text_requests_the_font_vertical_forms_for_every_glyph() {
    let mut state = build();
    state.text.set_vertical_text(true);
    for bytes in [OPEN_DOUBLE, COLON, DASH] {
        assert_eq!(draw(&mut state, bytes), (bytes.to_vec(), 10, 20, 0, true));
    }
    let mut turned = build();
    turned.text.set_vertical_text(true);
    turned.text.style.rotation = 1;
    assert_eq!(draw(&mut turned, DASH), (DASH.to_vec(), 10, 20, 1, true));
}

#[test]
fn vertical_text_undoes_the_script_nudges_for_glyphs_with_vertical_forms() {
    let mut state = build();
    state.text.set_vertical_text(true);
    assert_eq!(draw(&mut state, OPEN_CORNER), (OPEN_CORNER.to_vec(), 9, 21, 0, true));
    assert_eq!(draw(&mut state, COMMA), (COMMA.to_vec(), 10 - 14, 20 + 12, 0, true));
}

#[test]
fn vertical_text_leaves_multi_character_draws_alone() {
    let mut state = build();
    state.text.set_vertical_text(true);
    let both = [OPEN_DOUBLE, OPEN_CORNER].concat();
    assert_eq!(draw(&mut state, &both), (both, 10, 20, 0, true));
}

#[test]
fn gfx_host_forwards_the_vertical_text_flag() {
    let state = std::rc::Rc::new(std::cell::RefCell::new(build()));
    let mut host = GfxHost::new(std::rc::Rc::clone(&state));
    host.set_vertical_text(true);
    host.apply_domain(Domain::Graphics, "CGACT", &case(COMMA), 11, Some(3), Some(9));
    assert_eq!(last_draw(&state.borrow()), (COMMA.to_vec(), 10 - 14, 20 + 12, 0, true));
    host.set_vertical_text(false);
    host.apply_domain(Domain::Graphics, "CGACT", &case(COMMA), 11, Some(3), Some(10));
    assert_eq!(last_draw(&state.borrow()), (COMMA.to_vec(), 10, 20, 0, false));
}
