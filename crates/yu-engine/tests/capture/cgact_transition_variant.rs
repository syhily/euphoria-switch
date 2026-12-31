use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::cgact_transition::TransitionSource;
use crate::cgact_transition::cgact_transition_state;
use crate::cgact_transition_composite::cgact_transition_composite_state;
use crate::screen_copy_table;

pub(super) fn cgact_transition_variant_state(set: i64, anchored: bool, source: TransitionSource) -> GfxState {
    if matches!(source, TransitionSource::Asset) {
        return cgact_transition_state(set, anchored);
    }
    if matches!(
        source,
        TransitionSource::Text | TransitionSource::Group | TransitionSource::Screen
    ) {
        return cgact_transition_composite_state(set, anchored, source);
    }
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(1, 1));
    config.clear = yu_gfx::Clear::explicit([9, 11, 13, 255]);
    let mut gfx = GfxState::new(table.clone(), config);
    crate::attach_store(&mut gfx, crate::cgact_transition::cgact_transition_store());
    let target = |id: &[u8]| arg(&table, "CGACT", "ID", Value::Str(id.to_vec()));
    if matches!(source, TransitionSource::Fill) {
        for (id, color) in [(b"A".as_slice(), 0xff0000ffi64), (b"B", 0xffff0000)] {
            gfx.on_event(
                &(call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                        arg(&table, "CG", "E", Value::Int(0)),
                    ],
                )),
            );
            gfx.on_event(
                &(call(
                    1,
                    "CGACT",
                    vec![
                        target(id),
                        arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                        arg(&table, "CGACT", "SET", Value::Int(color)),
                    ],
                )),
            );
        }
    } else {
        for (id, file) in [
            (b"A2".as_slice(), b"transition-a2".as_slice()),
            (b"B2", b"transition-b2"),
        ] {
            gfx.set_asset_size(file, SizeU32 { width: 2, height: 1 });
            gfx.on_event(
                &(call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                    ],
                )),
            );
        }
        for (original, dest) in [(b"A2".as_slice(), b"A".as_slice()), (b"B2", b"B")] {
            let mut args = vec![
                arg(&table, "CGACT", "ID", Value::Str(original.to_vec())),
                arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                arg(
                    &table,
                    "CGACT",
                    if matches!(source, TransitionSource::Crop) {
                        "COPY2"
                    } else {
                        "COPY"
                    },
                    Value::Int(1),
                ),
            ];
            if matches!(source, TransitionSource::Crop) {
                for key in ["X", "Y", "X2", "Y2"] {
                    args.push(arg(&table, "CGACT", key, Value::Int(0)));
                }
            }
            gfx.on_event(&(call(1, "CGACT", args)));
        }
        for id in [b"A2".as_slice(), b"B2", b"A", b"B"] {
            gfx.on_event(
                &(call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                        arg(&table, "CG", "E", Value::Int(0)),
                    ],
                )),
            );
        }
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
        target(b"A"),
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
    gfx.retry_pending_ops();
    gfx
}
