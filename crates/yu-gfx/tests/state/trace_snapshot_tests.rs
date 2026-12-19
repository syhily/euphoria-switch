use yu_gfx::layer::LayerId;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::path;
use yu_gfx::state::*;
use yu_model::event::ArgValue;
use yu_model::value::Value;

#[test]
fn trace_command_rows_follow_the_command_targets() {
    let mut state = crate::support::state();
    let a = LayerId::new(b":/W0/A".to_vec());
    let numbered = LayerId::new(b":/W0/es.BT.NO.7".to_vec());
    state.create_image(&a, TextureRef::SolidBlack1x1, None);
    state.create_image(&numbered, TextureRef::SolidBlack1x1, None);
    let arg = |slot: u8, text: &str| ArgValue::new(slot, Value::Str(text.as_bytes().to_vec()));
    let snapshot_row = |state: &GfxState, path: &str| {
        let text = state.trace_snapshot();
        let start = text.find(&format!("[\"{path}\"")).unwrap();
        let mut depth = 0usize;
        let mut end = text.len();
        for (i, ch) in text[start..].char_indices() {
            if ch == '[' {
                depth += 1;
            } else if ch == ']' {
                depth -= 1;
                if depth == 0 {
                    end = start + i + 1;
                    break;
                }
            }
        }
        text[start..end].to_string()
    };
    let rows = state.trace_command_rows("CG", &[arg(0, "A")], None);
    let expected = snapshot_row(&state, ":/W0/A");
    assert_eq!(rows, format!("[{expected}]"));
    assert_eq!(state.trace_command_rows("CGEND", &[arg(0, "ZZZ")], None), "[null]");
    let both = state.trace_command_rows("CGACT", &[arg(0, "A"), arg(1, "ZZZ")], None);
    assert_eq!(both, format!("[{expected},null]"));
    let direct = state.trace_command_rows("CG", &[], Some((b"es.BT.NO", Some(7))));
    assert_eq!(direct, format!("[{}]", snapshot_row(&state, ":/W0/es.BT.NO.7")));
    assert_eq!(state.trace_command_rows("FONT", &[arg(0, "A")], None), "null");
}

#[test]
fn trace_state_snapshot_carries_layers_text_and_buffer_digest() {
    let mut state = crate::support::state();
    let id = path::normalize(b"A", None, false).path;
    state.create_image(&id, TextureRef::SolidBlack1x1, None);
    let layer = std::sync::Arc::make_mut(&mut state.nodes.get_mut(&id).unwrap().layer);
    layer.kind = LayerKind::Image {
        size: Some(SizeU32 { width: 1, height: 1 }),
    };
    layer.fill = Some([1, 2, 3, 4]);
    state.style.color = 0x112233;
    let text = state.trace_state_snapshot();
    assert!(text.starts_with("{\"layers\":["), "{text}");
    assert!(text.contains("\"text\":{\"size_x\":20,\"size_y\":20,\"color\":1122867,\"color2\":16777215,\"bold\":0,\"antialias\":1,\"draw_mode\":0,\"gradation\":1,\"rotation\":0}"), "{text}");
    assert!(
        text.contains(
            "\":/W0/A\":{\"w\":1,\"h\":1,\"hash\":\"9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a\"}"
        ),
        "{text}"
    );
    assert!(text.ends_with("}}"), "{text}");
}
