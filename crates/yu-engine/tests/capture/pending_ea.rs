use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::ParamTable;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

pub(super) fn ea_canvas(table: &ParamTable, id: &[u8]) -> VmEvent {
    call(
        1,
        "CG",
        vec![
            arg(table, "CG", "ID", Value::Str(id.to_vec())),
            arg(table, "CG", "Z", Value::Int(0)),
            arg(table, "CG", "FILE", Value::Str(Vec::new())),
            arg(table, "CG", "SX", Value::Int(3)),
            arg(table, "CG", "SY", Value::Int(2)),
        ],
    )
}

pub(super) fn ea_group(table: &ParamTable, id: &[u8]) -> VmEvent {
    call(
        1,
        "CG",
        vec![
            arg(table, "CG", "ID", Value::Str(id.to_vec())),
            arg(table, "CG", "Z", Value::Int(0)),
            arg(table, "CG", "SX", Value::Int(3)),
            arg(table, "CG", "SY", Value::Int(2)),
        ],
    )
}

pub(super) fn ea_query(gfx: &mut GfxState, table: &ParamTable, id: &[u8], key: &str) -> i64 {
    match gfx
        .query_info_with(
            "CGINFO",
            &[
                arg(table, "CGINFO", "ID", Value::Str(id.to_vec())),
                arg(table, "CGINFO", key, Value::Int(1)),
            ],
            None,
        )
        .unwrap()
    {
        Value::Int(value) => value,
        other => panic!("CGINFO[{key}] returned {other:?}"),
    }
}

#[test]
pub(super) fn ea_defers_normal_operations_until_frame_end() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    gfx.on_event(&(ea_canvas(&table, b"page")));
    gfx.on_event(
        &(call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CG", "E", Value::Int(0)),
                arg(&table, "CG", "A", Value::Int(128)),
            ],
        )),
    );
    gfx.on_event(
        &(call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CGACT", "RECTPAINT2", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(64)),
            ],
        )),
    );
    assert_eq!(ea_query(&mut gfx, &table, b"page", "E"), 1);
    assert_eq!(ea_query(&mut gfx, &table, b"page", "A"), 256);
    let page = yu_gfx::path::normalize(b"page", None, false).path;
    let layer = gfx.tree.layer(&page).unwrap();
    assert!(layer.pending_visible_dirty && layer.pending_alpha_dirty);
    assert_eq!((layer.pending_visible, layer.pending_alpha), (false, 128));

    gfx.on_event(&(VmEvent::FrameEnd { frame: 1 }));
    assert_eq!(ea_query(&mut gfx, &table, b"page", "E"), 0);
    assert_eq!(ea_query(&mut gfx, &table, b"page", "A"), 128);
    let layer = gfx.tree.layer(&page).unwrap();
    assert!(!layer.pending_visible_dirty && !layer.pending_alpha_dirty);
    assert_eq!((layer.pending_visible, layer.pending_alpha), (false, 128));
}

#[test]
pub(super) fn group_operations_flush_all_pending_ea() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    for ev in [
        ea_canvas(&table, b"page"),
        ea_group(&table, b"panel/"),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CG", "E", Value::Int(0)),
                arg(&table, "CG", "A", Value::Int(64)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![arg(&table, "CGACT", "ID", Value::Str(b"panel/".to_vec()))],
        ),
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(ea_query(&mut gfx, &table, b"page", "E"), 0);
    assert_eq!(ea_query(&mut gfx, &table, b"page", "A"), 64);

    for ev in [
        call(
            2,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CG", "E", Value::Int(1)),
                arg(&table, "CG", "A", Value::Int(32)),
            ],
        ),
        call(
            2,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"panel/".to_vec())),
                arg(&table, "CG", "SX", Value::Int(4)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(ea_query(&mut gfx, &table, b"page", "E"), 1);
    assert_eq!(ea_query(&mut gfx, &table, b"page", "A"), 32);
}

#[test]
pub(super) fn copy_preserves_target_pending_visibility_and_copies_pending_alpha() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    for ev in [
        ea_canvas(&table, b"source"),
        ea_canvas(&table, b"target"),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"source".to_vec())),
                arg(&table, "CG", "E", Value::Int(1)),
                arg(&table, "CG", "A", Value::Int(100)),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"target".to_vec())),
                arg(&table, "CG", "E", Value::Int(0)),
                arg(&table, "CG", "A", Value::Int(20)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"source".to_vec())),
                arg(&table, "CGACT", "ID2", Value::Str(b"target".to_vec())),
                arg(&table, "CGACT", "COPY", Value::Int(1)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    let target = yu_gfx::path::normalize(b"target", None, false).path;
    let layer = gfx.tree.layer(&target).unwrap();
    assert_eq!((layer.visible, layer.alpha), (true, 256));
    assert_eq!((layer.pending_visible, layer.pending_visible_dirty), (false, true));
    assert_eq!((layer.pending_alpha, layer.pending_alpha_dirty), (100, true));
}

#[test]
pub(super) fn fast_cg_relative_alpha_uses_live_value_for_every_write() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    gfx.on_event(&(ea_canvas(&table, b"page")));
    gfx.apply_cg_parts(b"page", None, &[arg(&table, "CG", "A", Value::Int(200))], 1, None, None);
    gfx.on_event(&(VmEvent::FrameEnd { frame: 1 }));
    let mut relative = arg(&table, "CG", "A", Value::Int(30));
    relative.offset = true;
    for _ in 0..2 {
        gfx.apply_cg_parts(b"page", None, &[relative.clone()], 2, None, None);
    }
    let page = yu_gfx::path::normalize(b"page", None, false).path;
    let layer = gfx.tree.layer(&page).unwrap();
    assert_eq!(layer.alpha, 200);
    assert_eq!((layer.pending_alpha, layer.pending_alpha_dirty), (230, true));
}
