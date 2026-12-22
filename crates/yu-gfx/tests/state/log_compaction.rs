use std::rc::Rc;

use yu_gfx::error;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::CopyKind;
use yu_gfx::op::ImageAction;
use yu_gfx::state::CopyOffsetPair;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_gfx::text::TextDraw;
use yu_gfx::text::TextStyle;
use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

use crate::support::snapshot_image_op;

pub(super) fn state() -> GfxState {
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

#[test]
fn image_log_compaction_is_explicit_per_state_config() {
    fn remaining(compact: bool) -> usize {
        let mut state = state();
        state.config.compact_image_log = compact;
        let source = LayerId::new(b"src");
        state.create_image(&source, TextureRef::SolidBlack1x1, None);
        state
            .baked_images
            .borrow_mut()
            .insert(source.clone(), (TextureRef::SolidBlack1x1, 256, 1));
        for _ in 0..4_096 {
            let mut op = snapshot_image_op(1, &source, CopyId(1));
            op.target = Some(source.clone());
            state.push_image_log(op);
        }
        state.on_event(&VmEvent::FrameStart { frame: 60 });
        state.image_log.len()
    }

    assert_eq!(remaining(false), 4_096);
    assert_eq!(remaining(true), 0);
}

#[test]
fn replacing_copy_keeps_readers_and_releases_unreferenced_metadata() {
    let mut state = state();
    let source = LayerId::new(b"src");
    let dest = LayerId::new(b"dest");
    let other = LayerId::new(b"other");
    state.create_image(&source, TextureRef::SolidBlack1x1, None);
    let copy = |state: &mut GfxState, from: &LayerId, to: &LayerId| {
        state.cgact_copy(
            CopyKind::Copy2,
            from,
            to,
            CopyOffsetPair {
                x: None,
                y: None,
                x2: None,
                y2: None,
            },
        );
        state.copy_log.last().unwrap().id
    };
    let first = copy(&mut state, &source, &dest);
    state.baked_copies.borrow_mut().insert(first);
    let next = copy(&mut state, &source, &dest);
    assert_eq!(state.copy_dest_counts[&dest], 1);
    assert!(!state.snapshot_regions.contains_key(&first));
    assert!(!state.baked_copies.borrow().contains(&first));
    assert!(state.snapshot_regions.contains_key(&next));
    copy(&mut state, &dest, &other);
    copy(&mut state, &source, &dest);
    assert_eq!(state.copy_dest_counts[&dest], 2);
    assert!(state.lookup_copy(next).is_some());
    assert!(state.snapshot_reads.contains_key(&next));
    copy(&mut state, &source, &other);
    assert!(!state.snapshot_reads.contains_key(&next));
    copy(&mut state, &source, &dest);
    assert_eq!(state.copy_dest_counts[&dest], 1);
    assert!(state.lookup_copy(next).is_none());
    let stale = state.copy_log.last().unwrap().id;
    state.set_layer_asset(&dest, b"replacement".to_vec(), SizeU32 { width: 4, height: 4 });
    copy(&mut state, &source, &dest);
    assert_eq!(state.copy_dest_counts[&dest], 1);
    assert!(state.lookup_copy(stale).is_none());
    assert!(!state.snapshot_regions.contains_key(&stale));
    let _ = state.snapshot_readers();
}

#[test]
fn cgend_prunes_logs_once_at_frame_end() {
    let mut state = state();
    let path = LayerId::new(b"tmp");
    state.create_image(&path, TextureRef::SolidBlack1x1, None);
    state.push_image_log(snapshot_image_op(10, &path, CopyId(9)));
    assert_eq!(state.image_log.len(), 1);

    let removed = state.remove_subtree(&path);
    state.pending_removed.extend(removed.iter().cloned());
    assert_eq!(state.image_log.len(), 1, "no log trimming at command time");
    state.on_event(&yu_model::event::VmEvent::FrameEnd { frame: 11 });
    assert!(
        state.image_log.is_empty(),
        "FrameEnd trims all of the frame's deletions at once"
    );
}

#[test]
fn recreated_layer_is_not_pruned_by_pending_removal() {
    let mut state = state();
    let path = LayerId::new(b"tmp");
    state.create_image(&path, TextureRef::SolidBlack1x1, None);
    let removed = state.remove_subtree(&path);
    state.pending_removed.extend(removed.iter().cloned());

    state.create_image(&path, TextureRef::SolidBlack1x1, None);
    state.push_image_log(snapshot_image_op(20, &path, CopyId(19)));
    state.on_event(&yu_model::event::VmEvent::FrameEnd { frame: 21 });
    assert_eq!(
        state.image_log.len(),
        1,
        "image-op entries of rebuilt layers must be kept"
    );
}

#[test]
fn file_reset_forgets_cross_layer_ops_and_preserves_immutable_sources() {
    let mut state = state();
    let dest = LayerId::new(b"dest");
    let target = LayerId::new(b"target");
    let mut mutable = snapshot_image_op(10, &dest, CopyId(1));
    mutable.target = Some(target.clone());
    mutable.source_texture = None;
    state.push_image_log(mutable);
    let mut immutable = snapshot_image_op(11, &dest, CopyId(2));
    immutable.target = Some(target.clone());
    immutable.source_texture = Some(TextureRef::Asset(std::sync::Arc::from(&b"asset.png"[..])));
    state.push_image_log(immutable);

    state.prune_rebound_image_ops(&dest, true);

    assert_eq!(state.image_log.len(), 1);
    assert_eq!(state.image_target_counts.get(&target), Some(&1));
    assert_eq!(
        state.image_log[0].source_texture,
        Some(TextureRef::Asset(std::sync::Arc::from(&b"asset.png"[..])))
    );
}

#[test]
fn recreated_temporary_layer_keeps_old_immutable_cross_layer_merge() {
    let mut state = state();
    let source = LayerId::new(b"tmp");
    let target = LayerId::new(b"target");
    let mut immutable = snapshot_image_op(10, &source, CopyId(1));
    immutable.target = Some(target.clone());
    immutable.source_texture = Some(TextureRef::Asset(std::sync::Arc::from(&b"asset.png"[..])));
    state.push_image_log(immutable);
    let mut mutable = snapshot_image_op(11, &source, CopyId(2));
    mutable.target = Some(target);
    mutable.source_texture = None;
    state.push_image_log(mutable);
    state.frame_start_seq = 100;

    state.create_image(&source, TextureRef::SolidBlack1x1, None);

    assert_eq!(state.image_log.len(), 1);
    assert_eq!(state.image_log[0].seq, 10);
    assert_eq!(state.image_target_counts.len(), 1);
}

#[test]
fn absent_cgend_diagnostic_dedupes_across_different_layer_names() {
    let mut state = state();
    state.cgend_names = vec![Some(std::rc::Rc::from("ID"))];
    for id in [b"MISSING_A".as_slice(), b"MISSING_B".as_slice()] {
        state.apply_cgend(&[ArgValue::new(0, Value::Str(id.to_vec()))]);
    }
    let frame = state.frame();
    let diagnostics: Vec<_> = frame
        .diagnostics
        .iter()
        .filter(|diag| diag.code == error::code::LAYER_ALREADY_ABSENT)
        .collect();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].detail,
        "deleting layer that never existed (idempotent no-op)"
    );
}

#[test]
fn cross_layer_scale_freezes_hidden_source_text_at_command_time() {
    let mut state = state();
    let source = LayerId::new(b":/W0/BUF");
    let dst = LayerId::new(b":/W0/DST");
    state.create_image(
        &source,
        TextureRef::SolidBlack1x1,
        Some(SizeU32 { width: 64, height: 24 }),
    );
    Rc::make_mut(&mut state.nodes.get_mut(&source).unwrap().layer).visible = false;
    let draw = TextDraw {
        target: source.clone(),
        bytes: b"A".to_vec(),
        codec: yu_format::Codec::Cp932,
        x: 0,
        y: 0,
        style: TextStyle::default(),
        set: 0,
        bno: None,
        image: None,
    };
    state.push_text_draw(&source, draw.clone());
    state.cgact_image(yu_gfx::op::ImageOpInput {
        name: "SIZE",
        action: ImageAction::SizeBilinear,
        source: source.clone(),
        target: Some(dst),
        set: None,
        set2: None,
        set_str: None,
        sx: Some(64.0),
        sy: Some(24.0),
        x: None,
        y: None,
        x2: None,
        y2: None,
        region_from_fixed: false,
    });
    state.clear_layer_texts(&source);
    let image = state.image_log.last().unwrap();
    assert_eq!(image.texts, [draw]);
    assert_ne!(image.texts_signature, 0);
}
