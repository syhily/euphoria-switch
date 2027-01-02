use std::sync::Arc;

use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::cgact_transition::TransitionSource;
use crate::screen_copy_table;

pub(super) const TRANSITION_SOURCES: [TransitionSource; 7] = [
    TransitionSource::Asset,
    TransitionSource::Copy,
    TransitionSource::Crop,
    TransitionSource::Fill,
    TransitionSource::Text,
    TransitionSource::Group,
    TransitionSource::Screen,
];

pub(super) fn cgact_transition_composite_state(set: i64, anchored: bool, source: TransitionSource) -> GfxState {
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(1, 1));
    config.clear = yu_gfx::Clear::explicit([9, 11, 13, 255]);
    let mut gfx = GfxState::new(table.clone(), config);
    crate::attach_store(&mut gfx, crate::cgact_transition::cgact_transition_store());
    if matches!(source, TransitionSource::Text) {
        gfx.text.set_text_rasterizer(|request| {
            let yu_gfx::state::TextPaintRequest::Draw(draw) = request else {
                return None;
            };
            let pixel = match draw.bytes.as_slice() {
                b"A" => [0, 0, 255, 255],
                b"B" => [255, 0, 0, 255],
                _ => return None,
            };
            let placement = yu_render::core::GlyphPlacement {
                x: draw.x as i32,
                y: draw.y as i32,
                blend: false,
                mask: None,
                image: Arc::new(yu_font::GlyphImage {
                    width: 1,
                    height: 1,
                    left: 0,
                    top: 0,
                    advance: 512,
                    rgba: pixel.to_vec(),
                }),
            };
            Some(yu_engine::engine::text_paint(vec![placement]))
        });
    }
    let specs: [(&[u8], &[u8], &[u8]); 2] = [(b"transition-a", b"A", b"A"), (b"transition-b", b"B", b"B")];
    for (file, dest, byte) in specs {
        gfx.set_asset_size(file, SizeU32 { width: 1, height: 1 });
        let source_id: &[u8] = match source {
            TransitionSource::Text => b"TEXT",
            TransitionSource::Group => b"GROUP/",
            TransitionSource::Screen => b"SRC",
            _ => unreachable!(),
        };
        let create_id = if matches!(source, TransitionSource::Group) {
            b"GROUP/PIXEL".as_slice()
        } else {
            source_id
        };
        let mut create = vec![
            arg(&table, "CG", "ID", Value::Str(create_id.to_vec())),
            arg(&table, "CG", "Z", Value::Int(0)),
            arg(
                &table,
                "CG",
                "FILE",
                Value::Str(if matches!(source, TransitionSource::Text | TransitionSource::Group) {
                    Vec::new()
                } else {
                    file.to_vec()
                }),
            ),
            arg(
                &table,
                "CG",
                "E",
                Value::Int(i64::from(matches!(
                    source,
                    TransitionSource::Group | TransitionSource::Screen
                ))),
            ),
        ];
        if matches!(source, TransitionSource::Text | TransitionSource::Group) {
            create.push(arg(&table, "CG", "SX", Value::Int(1)));
            create.push(arg(&table, "CG", "SY", Value::Int(1)));
        }
        if matches!(source, TransitionSource::Group) {
            gfx.on_event(
                &(call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(b"GROUP/".to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "E", Value::Int(1)),
                        arg(&table, "CG", "SX", Value::Int(1)),
                        arg(&table, "CG", "SY", Value::Int(1)),
                    ],
                )),
            );
        }
        gfx.on_event(&(call(1, "CG", create)));
        if matches!(source, TransitionSource::Group) {
            gfx.on_event(
                &(call(
                    1,
                    "CGACT",
                    vec![
                        arg(&table, "CGACT", "ID", Value::Str(create_id.to_vec())),
                        arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                        arg(
                            &table,
                            "CGACT",
                            "SET",
                            Value::Int(if byte == b"A" { 0xff0000ff } else { 0xffff0000 }),
                        ),
                    ],
                )),
            );
        }
        match source {
            TransitionSource::Text => {
                gfx.on_event(
                    &(call(
                        1,
                        "CGACT",
                        vec![
                            arg(&table, "CGACT", "ID", Value::Str(source_id.to_vec())),
                            arg(&table, "CGACT", "TEXT", Value::Int(1)),
                            arg(&table, "CGACT", "SETSTR", Value::Str(byte.to_vec())),
                        ],
                    )),
                );
                gfx.on_event(
                    &(call(
                        1,
                        "CGACT",
                        vec![
                            arg(&table, "CGACT", "ID", Value::Str(source_id.to_vec())),
                            arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                            arg(&table, "CGACT", "COPY2", Value::Int(1)),
                        ],
                    )),
                );
            }
            TransitionSource::Group => {
                for ev in [
                    call(
                        1,
                        "CGACT",
                        vec![
                            arg(&table, "CGACT", "ID", Value::Str(source_id.to_vec())),
                            arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                            arg(&table, "CGACT", "COPY2", Value::Int(1)),
                        ],
                    ),
                    call(
                        1,
                        "CG",
                        vec![
                            arg(&table, "CG", "ID", Value::Str(source_id.to_vec())),
                            arg(&table, "CG", "E", Value::Int(0)),
                        ],
                    ),
                ] {
                    gfx.on_event(&ev);
                }
            }
            TransitionSource::Screen => {
                for ev in [
                    call(
                        1,
                        "CGACT",
                        vec![
                            arg(&table, "CGACT", "ID", Value::Str(b":/W0/".to_vec())),
                            arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                            arg(&table, "CGACT", "COPY2", Value::Int(1)),
                        ],
                    ),
                    call(
                        1,
                        "CG",
                        vec![
                            arg(&table, "CG", "ID", Value::Str(source_id.to_vec())),
                            arg(&table, "CG", "E", Value::Int(0)),
                        ],
                    ),
                ] {
                    gfx.on_event(&ev);
                }
            }
            _ => unreachable!(),
        }
        gfx.on_event(
            &(call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(dest.to_vec())),
                    arg(&table, "CG", "E", Value::Int(0)),
                ],
            )),
        );
    }
    gfx.set_asset_size(b"transition-target", SizeU32 { width: 1, height: 1 });
    gfx.on_event(
        &(call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(b"transition-target".to_vec())),
                arg(&table, "CG", "E", Value::Int(1)),
            ],
        )),
    );
    let mut args = vec![
        arg(&table, "CGACT", "ID", Value::Str(b"A".to_vec())),
        arg(&table, "CGACT", "ID2", Value::Str(b"B".to_vec())),
        arg(&table, "CGACT", "ID3", Value::Str(b"OUT".to_vec())),
        arg(&table, "CGACT", "TRANSITION", Value::Int(1)),
        arg(&table, "CGACT", "SET", Value::Int(set)),
    ];
    if anchored {
        args.push(arg(&table, "CGACT", "X", Value::Int(0)));
        args.push(arg(&table, "CGACT", "Y", Value::Int(0)));
    }
    for ev in [
        VmEvent::FrameStart { frame: 2 },
        call(2, "CGACT", args),
        VmEvent::FrameEnd { frame: 2 },
    ] {
        gfx.on_event(&ev);
    }
    gfx
}
