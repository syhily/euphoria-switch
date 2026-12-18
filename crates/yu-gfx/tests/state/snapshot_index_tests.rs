use std::sync::Arc;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::{CopyId, EngineValue, LayerId, LayerKind, SizeU32, TextureRef};
use yu_gfx::op::{CopyKind, ImageAction, ImageOp, OpStatus};
use yu_gfx::state::*;
use yu_gfx::table::ParamTable;
use yu_gfx::text::{TextDraw, TextStyle};
use yu_gfx::{error, path};
use yu_model::event::{ArgValue, Domain, VmEvent};
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::{evidence, repo_str};

fn state() -> GfxState {
    let table = yu_format::yscm::CommandTable {
        version: 495,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

fn snapshot_image_op(seq: u64, source: &LayerId, snapshot: CopyId) -> ImageOp {
    ImageOp {
        seq,
        source: source.clone(),
        source2: None,
        source3: None,
        target: None,
        source_texture: Some(TextureRef::Snapshot(snapshot)),
        target_base: None,
        texts: Vec::new(),
        texts_signature: 0,
        action: ImageAction::Merge,
        set: None,
        set2: None,
        set_str: None,
        sx: None,
        sy: None,
        x: None,
        y: None,
        x2: None,
        y2: None,
        region_from_fixed: false,
        alpha_aware: false,
        source_alpha: 256,
        target_alpha: 256,
        resize_base: None,
        status: OpStatus::Executable,
    }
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
            let op = snapshot_image_op(1, &source, CopyId(1));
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
        state.cgact_copy(CopyKind::Copy2, from, to, None, None, None, None);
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
    state.set_layer_asset(
        &dest,
        b"replacement".to_vec(),
        SizeU32 {
            width: 4,
            height: 4,
        },
    );
    copy(&mut state, &source, &dest);
    assert_eq!(state.copy_dest_counts[&dest], 1);
    assert!(state.lookup_copy(stale).is_none());
    assert!(!state.snapshot_regions.contains_key(&stale));
    let _ = state.snapshot_readers();
}

#[test]
fn cgend_prunes_logs_once_at_frame_end() {
    let mut state = state();
    let path = LayerId::new(b"tmp".to_vec());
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
    let path = LayerId::new(b"tmp".to_vec());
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
    let dest = LayerId::new(b"dest".to_vec());
    let target = LayerId::new(b"target".to_vec());
    let mut mutable = snapshot_image_op(10, &dest, CopyId(1));
    mutable.target = Some(target.clone());
    mutable.source_texture = None;
    state.push_image_log(mutable);
    let mut immutable = snapshot_image_op(11, &dest, CopyId(2));
    immutable.target = Some(target.clone());
    immutable.source_texture = Some(TextureRef::Asset(b"asset.png".to_vec()));
    state.push_image_log(immutable);

    state.prune_rebound_image_ops(&dest, true);

    assert_eq!(state.image_log.len(), 1);
    assert_eq!(state.image_target_counts.get(&target), Some(&1));
    assert_eq!(
        state.image_log[0].source_texture,
        Some(TextureRef::Asset(b"asset.png".to_vec()))
    );
}

#[test]
fn recreated_temporary_layer_keeps_old_immutable_cross_layer_merge() {
    let mut state = state();
    let source = LayerId::new(b"tmp".to_vec());
    let target = LayerId::new(b"target".to_vec());
    let mut immutable = snapshot_image_op(10, &source, CopyId(1));
    immutable.target = Some(target.clone());
    immutable.source_texture = Some(TextureRef::Asset(b"asset.png".to_vec()));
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
    let source = LayerId::new(b":/W0/BUF".to_vec());
    let dst = LayerId::new(b":/W0/DST".to_vec());
    state.create_image(
        &source,
        TextureRef::SolidBlack1x1,
        Some(SizeU32 {
            width: 64,
            height: 24,
        }),
    );
    Arc::make_mut(&mut state.nodes.get_mut(&source).unwrap().layer).visible = false;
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
    state.cgact_image(
        "SIZE",
        ImageAction::SizeBilinear,
        &source,
        Some(dst),
        None,
        None,
        None,
        Some(64.0),
        Some(24.0),
        None,
        None,
        None,
        None,
        false,
    );
    state.clear_layer_texts(&source);
    let image = state.image_log.last().unwrap();
    assert_eq!(image.texts, [draw]);
    assert_ne!(image.texts_signature, 0);
}

#[test]
fn repeated_cross_scale_reuse_follows_the_input_texture_not_a_buffer_address() {
    let mut state = state();
    let assets = yu_gfx::ResidentAssets::default();
    let mut store = Vec::new();
    let publish =
        |store: &mut Vec<std::rc::Rc<yu_gfx::surface::Texture>>, name: &[u8], base: u8| {
            let key: std::rc::Rc<[u8]> = std::rc::Rc::from(name);
            let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
                width: 4,
                height: 2,
                rgba: (0..8u8)
                    .flat_map(|n| [base.wrapping_add(n * 3), n, 255 - n, 255])
                    .collect(),
            });
            assets.publish(key.clone(), &pixels);
            store.push(pixels);
            key.to_vec()
        };
    let a = LayerId::new(b":/W0/A".to_vec());
    let b = LayerId::new(b":/W0/B".to_vec());
    let c = LayerId::new(b":/W0/C".to_vec());
    let d = LayerId::new(b":/W0/D".to_vec());
    for (layer, name, base) in [(&a, b"a.png".as_slice(), 0), (&d, b"d.png".as_slice(), 40)] {
        state.create_image(
            layer,
            TextureRef::Asset(publish(&mut store, name, base)),
            Some(SizeU32 {
                width: 4,
                height: 2,
            }),
        );
    }
    state.set_resident_assets(assets);
    state.cgact_copy(CopyKind::Copy2, &a, &c, None, None, None, None);
    let clean = |state: &GfxState| {
        assert!(
            state
                .diagnostics()
                .iter()
                .all(|diag| matches!(diag.severity, "Info" | "Verbose")),
            "{:?}",
            state.diagnostics()
        );
    };
    let size2 = |state: &mut GfxState, input: &LayerId| {
        state.cgact_image(
            "SIZE2",
            ImageAction::SizeBilinear,
            input,
            Some(b.clone()),
            None,
            None,
            None,
            Some(2.0),
            Some(1.0),
            None,
            None,
            None,
            None,
            false,
        );
        clean(state);
    };
    let version = |state: &GfxState| match &state.nodes[&b].layer.texture {
        TextureRef::Snapshot(id) => *id,
        other => panic!("B shows {other:?}"),
    };
    let pixels = |state: &GfxState, id: CopyId| {
        state
            .frozen_surface(id)
            .unwrap()
            .pixel(0, 0)
            .unwrap()
            .to_vec()
    };
    size2(&mut state, &c);
    let first = version(&state);
    size2(&mut state, &c);
    assert_eq!(version(&state), first);
    let first_pixels = pixels(&state, first);
    state.cgact_copy(CopyKind::Copy2, &d, &c, None, None, None, None);
    clean(&state);
    assert!(matches!(
        state.nodes[&c].layer.texture,
        TextureRef::Snapshot(_)
    ));
    size2(&mut state, &c);
    let second = version(&state);
    assert_ne!(second, first);
    assert_ne!(pixels(&state, second), first_pixels);
    size2(&mut state, &c);
    assert_eq!(version(&state), second);
}

#[test]
fn identical_scales_of_one_input_share_pixels_across_targets() {
    let mut state = state();
    let assets = yu_gfx::ResidentAssets::default();
    let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"a.png".as_slice());
    let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
        width: 4,
        height: 2,
        rgba: (0..8u8).flat_map(|n| [n * 3, n, 255 - n, 255]).collect(),
    });
    assets.publish(key.clone(), &pixels);
    let a = LayerId::new(b":/W0/A".to_vec());
    let b = LayerId::new(b":/W0/B".to_vec());
    let c = LayerId::new(b":/W0/C".to_vec());
    let d = LayerId::new(b":/W0/D".to_vec());
    state.create_image(
        &a,
        TextureRef::Asset(key.to_vec()),
        Some(SizeU32 {
            width: 4,
            height: 2,
        }),
    );
    state.set_resident_assets(assets);
    let _ = pixels;
    let size2 = |state: &mut GfxState, target: &LayerId, width: f64, height: f64| {
        state.cgact_image(
            "SIZE2",
            ImageAction::SizeBilinear,
            &a,
            Some(target.clone()),
            None,
            None,
            None,
            Some(width),
            Some(height),
            None,
            None,
            None,
            None,
            false,
        );
        assert!(
            state
                .diagnostics()
                .iter()
                .all(|diag| matches!(diag.severity, "Info" | "Verbose")),
            "{:?}",
            state.diagnostics()
        );
    };
    let version = |state: &GfxState, layer: &LayerId| match &state.nodes[layer].layer.texture {
        TextureRef::Snapshot(id) => *id,
        other => panic!("{:?} shows {other:?}", layer.display()),
    };
    size2(&mut state, &b, 2.0, 1.0);
    size2(&mut state, &c, 2.0, 1.0);
    size2(&mut state, &d, 1.0, 1.0);
    let (sb, sc, sd) = (
        version(&state, &b),
        version(&state, &c),
        version(&state, &d),
    );
    assert_ne!(sb, sc);
    let rgba = |state: &GfxState, id: CopyId| state.frozen_surface(id).unwrap().to_texture().rgba;
    let fresh = state
        .layer_surface(&a)
        .unwrap()
        .scaled(
            SizeU32 {
                width: 2,
                height: 1,
            },
            true,
            None,
            state.config.scale_profile,
        )
        .to_texture()
        .rgba;
    assert_eq!(rgba(&state, sb), fresh);
    assert_eq!(rgba(&state, sc), fresh);
    assert_ne!(rgba(&state, sd), fresh);
}

#[test]
fn size4_value_selects_box_filter_or_supersampler() {
    use yu_model::event::{ArgValue, Domain, VmEvent};
    let params = ["ID", "ID2", "SIZE4", "SX", "SY"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let slot = |n: &str| {
        table
            .params("CGACT")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let assets = yu_gfx::ResidentAssets::default();
    let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"a.png".as_slice());
    let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
        width: 5,
        height: 4,
        rgba: (0..20u8)
            .flat_map(|i| [i, 10 + i, 20 + i, 30 + i])
            .collect(),
    });
    assets.publish(key.clone(), &pixels);
    let a = LayerId::new(b":/W0/A".to_vec());
    let b = LayerId::new(b":/W0/B".to_vec());
    let size = SizeU32 {
        width: 5,
        height: 4,
    };
    state.create_image(&a, TextureRef::Asset(key.to_vec()), Some(size));
    state.create_image(&b, TextureRef::SolidBlack1x1, Some(size));
    state.set_resident_assets(assets);
    let act = |state: &mut GfxState, value: i64| {
        let args = vec![
            ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
            ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
            ArgValue::new(slot("SIZE4"), Value::Int(value)),
            ArgValue::new(slot("SX"), Value::Int(3)),
            ArgValue::new(slot("SY"), Value::Int(3)),
        ];
        let before = state.diagnostics().len();
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args,
            script: None,
            pc: None,
        }]);
        state.diagnostics()[before..]
            .iter()
            .map(|d| (d.code.clone(), d.severity))
            .collect::<Vec<_>>()
    };
    let source = state.layer_surface(&a).unwrap();
    let shown = |state: &GfxState| match &state.nodes[&b].layer.texture {
        TextureRef::Snapshot(id) => state.frozen_surface(*id).unwrap().to_texture().rgba,
        other => panic!("B shows {other:?}"),
    };
    assert!(act(&mut state, 4).is_empty());
    assert_eq!(
        shown(&state),
        source
            .clone()
            .size4(
                SizeU32 {
                    width: 3,
                    height: 3
                },
                None,
                state.config.scale_profile
            )
            .unwrap()
            .to_texture()
            .rgba
    );
    let second = act(&mut state, 1);
    assert!(
        second.is_empty(),
        "{second:?} all={:?}",
        state.diagnostics()
    );
    assert_eq!(
        shown(&state),
        source
            .size4_supersample(
                SizeU32 {
                    width: 3,
                    height: 3
                },
                None
            )
            .unwrap()
            .to_texture()
            .rgba
    );
    let supersampled = shown(&state);
    let diags = act(&mut state, 2);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].1, "Unimplemented");
    assert_eq!(shown(&state), supersampled);
}

#[test]
fn diagnostic_cache_and_extra_image_diagnostics_remain_sorted() {
    let mut state = state();
    state.push_diag("ZTEST", error::verbose("zz.test", "last"));
    state.push_diag("ATEST", error::verbose("aa.test", "first"));
    let id = LayerId::new(b"TEXT".to_vec());
    state
        .text_draws
        .entry(id.clone())
        .or_default()
        .draws
        .push_back(TextDraw {
            target: id,
            bytes: vec![b'A'],
            codec: yu_format::Codec::Cp932,
            x: 0,
            y: 0,
            style: TextStyle::default(),
            set: 0,
            bno: None,
            image: Some(yu_gfx::text::TextImage {
                asset: b"glyph.png".to_vec(),
                cell: None,
                width: 1,
                height: 1,
                tint: None,
            }),
        });

    for _ in 0..2 {
        let frame = state.frame();
        assert!(frame.diagnostics.windows(2).all(|pair| (
            &pair[0].code,
            &pair[0].command,
            &pair[0].detail
        ) <= (
            &pair[1].code,
            &pair[1].command,
            &pair[1].detail
        )));
        assert_eq!(
            frame
                .diagnostics
                .iter()
                .filter(|diag| diag.code == "gfx.text.image_draws")
                .count(),
            1
        );
    }
}

#[test]
fn reusing_a_source_only_layer_prunes_mutable_image_reads() {
    let mut state = state();
    let path = LayerId::new(b"tmp".to_vec());
    let mut op = snapshot_image_op(571, &path, CopyId(551));
    op.target = Some(LayerId::new(b"dest".to_vec()));
    op.source_texture = None;
    state.push_image_log(op);
    state.frame_start_seq = 1000;
    state.create_image(&path, TextureRef::SolidBlack1x1, None);
    assert!(state.image_log.is_empty());
    assert!(state.image_source_counts.is_empty());
}

#[test]
fn create_image_rebuilds_snapshot_readers_after_pruning_old_layers() {
    let mut state = state();
    let path = LayerId::new(b"tmp".to_vec());
    state.push_image_log(snapshot_image_op(571, &path, CopyId(551)));
    state.push_image_log(snapshot_image_op(574, &path, CopyId(553)));
    state.frame_start_seq = 1_000;

    state.create_image(&path, TextureRef::SolidBlack1x1, None);

    assert_eq!(state.snapshot_readers(), state.scan_snapshot_readers());
    assert!(!state.snapshot_reads.contains_key(&CopyId(551)));
    assert!(!state.snapshot_reads.contains_key(&CopyId(553)));
}

#[test]
fn deferred_image_op_retries_after_target_creation() {
    let mut state = state();
    let source = LayerId::new(b"src");
    let target = LayerId::new(b"dst");
    state.create_image(&source, TextureRef::SolidBlack1x1, None);
    let mut op = snapshot_image_op(10, &source, CopyId(1));
    op.target = Some(target.clone());
    op.source_texture = None;
    op.action = ImageAction::Merge;
    state.push_image_log(op);
    state.on_event(&VmEvent::FrameStart { frame: 1 });
    assert_eq!(state.image_log.len(), 1);
    assert_eq!(state.image_log[0].seq, 10);
    state.create_image(&target, TextureRef::SolidBlack1x1, None);
    state.on_event(&VmEvent::FrameStart { frame: 2 });
    assert!(state.image_log.iter().all(|entry| entry.seq != 10));
}

#[test]
fn trace_snapshot_escapes_bytes_as_json() {
    let mut state = state();
    let id = LayerId::new(b":/W0/a\"b\\c\x94\x5c\x01".to_vec());
    let mask = LayerId::new(b"m\x81\x40".to_vec());
    state.create_image(
        &id,
        TextureRef::Asset(b"cg/\x93\x5c\x01.png".to_vec()),
        None,
    );
    let node = state.nodes.get_mut(&id).unwrap();
    std::sync::Arc::make_mut(&mut node.layer).mask = Some(mask);
    let line = state.trace_snapshot();
    assert!(
        line.contains(":/W0/a\\\"b\\\\c\\u0094\\\\\\u0001\",\"image\","),
        "{line}"
    );
    assert!(
        line.contains(",\"asset:cg/\\u0093\\\\\\u0001.png\","),
        "{line}"
    );
    assert!(line.ends_with("\"m\\u0081@\"]]}"), "{line}");
}

#[test]
fn trace_command_rows_follow_the_command_targets() {
    use yu_model::event::ArgValue;
    let mut state = state();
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
    assert_eq!(
        state.trace_command_rows("CGEND", &[arg(0, "ZZZ")], None),
        "[null]"
    );
    let both = state.trace_command_rows("CGACT", &[arg(0, "A"), arg(1, "ZZZ")], None);
    assert_eq!(both, format!("[{expected},null]"));
    let direct = state.trace_command_rows("CG", &[], Some((b"es.BT.NO", Some(7))));
    assert_eq!(
        direct,
        format!("[{}]", snapshot_row(&state, ":/W0/es.BT.NO.7"))
    );
    assert_eq!(
        state.trace_command_rows("FONT", &[arg(0, "A")], None),
        "null"
    );
}

#[test]
fn trace_state_snapshot_carries_layers_text_and_buffer_digest() {
    let mut state = state();
    let id = path::normalize(b"A", None, false).path;
    state.create_image(&id, TextureRef::SolidBlack1x1, None);
    let layer = std::sync::Arc::make_mut(&mut state.nodes.get_mut(&id).unwrap().layer);
    layer.kind = LayerKind::Image {
        size: Some(SizeU32 {
            width: 1,
            height: 1,
        }),
    };
    layer.fill = Some([1, 2, 3, 4]);
    state.style.color = 0x112233;
    let text = state.trace_state_snapshot();
    assert!(text.starts_with("{\"layers\":["), "{text}");
    assert!(text.contains("\"text\":{\"size_x\":20,\"size_y\":20,\"color\":1122867,\"color2\":16777215,\"bold\":0,\"antialias\":1,\"draw_mode\":0,\"gradation\":1,\"rotation\":0}"), "{text}");
    assert!(
        text.contains("\":/W0/A\":{\"w\":1,\"h\":1,\"hash\":\"9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a\"}"),
        "{text}"
    );
    assert!(text.ends_with("}}"), "{text}");
}

#[test]
fn cgact_implicit_layers_match_the_engine() {
    use yu_test_support::evidence::{get, rows};
    let cgact_slots: [(&str, u8); 17] = [
        ("ID", 0),
        ("ID2", 1),
        ("ID3", 2),
        ("ID4", 3),
        ("SET", 5),
        ("SX", 12),
        ("SY", 13),
        ("SIZE", 20),
        ("MERGE", 30),
        ("RESIZE", 37),
        ("VERTICAL", 40),
        ("HORIZONTAL", 41),
        ("REVERSE", 51),
        ("RECTPAINT2", 53),
        ("COPY", 58),
        ("COPY2", 59),
        ("SWAP", 60),
    ];
    let named = |slot: u8| -> Box<str> {
        cgact_slots
            .iter()
            .find(|(_, s)| *s == slot)
            .map_or_else(|| format!("@{slot}").into(), |(n, _)| (*n).into())
    };
    let is_text = |slot: u8| slot < 4;
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CGACT".into(),
                argc: 61,
                args: (0..61u8)
                    .map(|slot| yu_format::yscm::Arg {
                        name: named(slot),
                        flag: u8::from(is_text(slot)),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let parse_args = |text: &str| -> Vec<yu_model::event::ArgValue> {
        text.trim_matches(|c| c == '[' || c == ']')
            .split("],[")
            .map(|item| {
                let mut parts = item.splitn(2, ',');
                let slot: u8 = parts.next().unwrap().parse().unwrap();
                let raw = parts.next().unwrap();
                let value = if let Some(text) = raw.strip_prefix('"') {
                    Value::Str(text.trim_matches('"').as_bytes().to_vec())
                } else {
                    Value::Int(raw.parse().unwrap())
                };
                yu_model::event::ArgValue::new(slot, value)
            })
            .collect()
    };
    let mut cases = 0;
    for text in [
        repo_str!("/reverse/evidence/cgact_implicit_vectors.flat.tsv"),
        repo_str!("/reverse/evidence/cgact_implicit_vectors_game.flat.tsv"),
    ] {
        let evidence = rows(text);
        let names = evidence
            .iter()
            .filter_map(|(path, _)| path.strip_suffix(".created"))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert_eq!(names.len(), 20, "{names:?}");
        for case in names {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
            let src = LayerId::new(b":/W0/SRC".to_vec());
            state.create_image(
                &src,
                TextureRef::SolidBlack1x1,
                Some(yu_gfx::layer::SizeU32 {
                    width: 575,
                    height: 768,
                }),
            );
            state.consume_events(&[VmEvent::DomainCall {
                frame: 0,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: parse_args(get(&evidence, &format!("{case}.args"))),
                script: None,
                pc: None,
            }]);
            let new = LayerId::new(b":/W0/NEW".to_vec());
            let created = get(&evidence, &format!("{case}.created")) == "true";
            assert_eq!(
                state.nodes.contains_key(&new),
                created,
                "{case}: created {}",
                state.nodes.contains_key(&new)
            );
            if created {
                let layer = &state.nodes[&new].layer;
                assert_eq!(layer.z, 1, "{case}: z");
                assert_eq!(
                    get(&evidence, &format!("{case}.layer.z"))
                        .parse::<i64>()
                        .unwrap(),
                    layer.z,
                    "{case}: evidence z"
                );
                assert_eq!(layer.alpha, 256, "{case}: alpha");
                assert_eq!(
                    get(&evidence, &format!("{case}.layer.alpha"))
                        .parse::<i16>()
                        .unwrap(),
                    layer.alpha,
                    "{case}: evidence alpha"
                );
                assert!(layer.visible, "{case}: visible");
                assert_eq!(
                    get(&evidence, &format!("{case}.layer.visible")),
                    "1",
                    "{case}"
                );
                if case != "RESIZE.ID2" {
                    let size = state
                        .layer_surface_size(&new)
                        .unwrap_or(yu_gfx::layer::SizeU32 {
                            width: 1,
                            height: 1,
                        });
                    assert_eq!(
                        (
                            get(&evidence, &format!("{case}.layer.w"))
                                .parse::<u32>()
                                .unwrap(),
                            get(&evidence, &format!("{case}.layer.h"))
                                .parse::<u32>()
                                .unwrap()
                        ),
                        (size.width, size.height),
                        "{case}: evidence size"
                    );
                }
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 40);
    let diff = evidence!("cgact_implicit_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "20");
    assert_eq!(get(&diff, "compared_cases"), "20");
    for (path, value) in &diff {
        if path.ends_with(".identical") {
            assert_eq!(value, "true", "{path}");
        }
    }
}

#[test]
fn resize_into_id2_matches_the_engine() {
    use yu_test_support::evidence::{children, get, ints, rows};
    let named: [(&str, u8); 9] = [
        ("ID", 0),
        ("ID2", 1),
        ("X", 8),
        ("Y", 9),
        ("X2", 10),
        ("Y2", 11),
        ("SX", 12),
        ("SY", 13),
        ("RESIZE", 37),
    ];
    let cg_named: [(&str, u8); 6] = [
        ("ID", 0),
        ("E", 1),
        ("Z", 5),
        ("SX", 6),
        ("SY", 7),
        ("FILE", 29),
    ];
    let command = |name: &str, argc: u8, named: &[(&str, u8)]| yu_format::yscm::Command {
        name: name.into(),
        argc,
        args: (0..argc)
            .map(|slot| yu_format::yscm::Arg {
                name: named
                    .iter()
                    .find(|(_, s)| *s == slot)
                    .map_or_else(|| format!("@{slot}").into(), |(n, _)| (*n).into()),
                flag: u8::from(named.iter().any(|(n, _)| *n == "FILE") && slot == 29),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![command("CG", 38, &cg_named), command("CGACT", 61, &named)],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let parse_args = |text: &str| -> Vec<yu_model::event::ArgValue> {
        text.trim_matches(|c| c == '[' || c == ']')
            .split("],[")
            .filter(|item| !item.is_empty())
            .map(|item| {
                let mut parts = item.splitn(2, ',');
                let slot: u8 = parts.next().unwrap().parse().unwrap();
                let raw = parts.next().unwrap();
                let value = if let Some(text) = raw.strip_prefix('"') {
                    Value::Str(text.trim_matches('"').as_bytes().to_vec())
                } else {
                    Value::Int(raw.parse().unwrap())
                };
                yu_model::event::ArgValue::new(slot, value)
            })
            .collect()
    };
    let mut cases = 0;
    for text in [
        repo_str!("/reverse/evidence/resize_id2_vectors.flat.tsv"),
        repo_str!("/reverse/evidence/resize_id2_vectors_game.flat.tsv"),
    ] {
        let evidence = rows(text);
        for case in ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9"] {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
            let (w, h) = (
                get(&evidence, &format!("{case}.source.layer.w"))
                    .parse::<u32>()
                    .unwrap(),
                get(&evidence, &format!("{case}.source.layer.h"))
                    .parse::<u32>()
                    .unwrap(),
            );
            let src = LayerId::new(b":/W0/SRC".to_vec());
            let new = LayerId::new(b":/W0/NEW".to_vec());
            let assets = yu_gfx::ResidentAssets::default();
            let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"tip_c01.png".as_slice());
            let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
                width: w,
                height: h,
                rgba: (0..w as usize * h as usize)
                    .flat_map(|n| [(n % w as usize) as u8, (n / w as usize) as u8, 7, 200])
                    .collect(),
            });
            assets.publish(key.clone(), &pixels);
            assets.set_alpha_channel(key.clone(), true);
            state.set_resident_assets(assets);
            state.create_image(
                &src,
                TextureRef::Asset(key.to_vec()),
                Some(yu_gfx::layer::SizeU32 {
                    width: w,
                    height: h,
                }),
            );
            {
                let node = state.nodes.get_mut(&src).unwrap();
                let layer = Arc::make_mut(&mut node.layer);
                layer.z = 9;
            }
            for pre in children(&evidence, &format!("{case}.pre")) {
                let path = format!("{case}.pre.{pre}");
                let name = get(&evidence, &format!("{path}.command")).trim_matches('"');
                state.consume_events(&[VmEvent::DomainCall {
                    frame: 0,
                    domain: Domain::Graphics,
                    name: name.into(),
                    args: parse_args(get(&evidence, &format!("{path}.args"))),
                    script: None,
                    pc: None,
                }]);
            }
            assert_eq!(
                state.nodes.contains_key(&new),
                get(&evidence, &format!("{case}.existed_before")) == "true",
                "{case}: existed before"
            );
            state.consume_events(&[VmEvent::DomainCall {
                frame: 0,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: parse_args(get(&evidence, &format!("{case}.args"))),
                script: None,
                pc: None,
            }]);
            assert!(
                state
                    .diagnostics()
                    .iter()
                    .all(|d| matches!(d.severity, "Info" | "Verbose")),
                "{case}: {:?}",
                state.diagnostics()
            );
            assert_eq!(
                state.nodes.contains_key(&new),
                get(&evidence, &format!("{case}.created")) == "true",
                "{case}: created"
            );
            let target = if get(&evidence, &format!("{case}.target")).trim_matches('"') == "NEW" {
                &new
            } else {
                &src
            };
            let layer = &state.nodes[target].layer;
            assert_eq!(
                layer.z,
                get(&evidence, &format!("{case}.layer.z"))
                    .parse::<i64>()
                    .unwrap(),
                "{case}: z"
            );
            assert_eq!(layer.alpha, 256, "{case}: alpha");
            assert!(layer.visible, "{case}: visible");
            assert_eq!(
                u8::from(layer.alpha_aware),
                get(&evidence, &format!("{case}.layer.flag7e"))
                    .parse::<u8>()
                    .unwrap(),
                "{case}: flag7e"
            );
            let size = state.layer_surface_size(target).expect("target size");
            assert_eq!(
                (size.width, size.height),
                (
                    get(&evidence, &format!("{case}.layer.w"))
                        .parse::<u32>()
                        .unwrap(),
                    get(&evidence, &format!("{case}.layer.h"))
                        .parse::<u32>()
                        .unwrap()
                ),
                "{case}: size"
            );
            let deltas: Vec<i64> = ints(get(&evidence, &format!("{case}.resize_kernel_calls")));
            let (dx, dy) = (deltas[0], deltas[2]);
            let surface = state.layer_surface(target).expect("frozen target");
            let (sx, sy) = ((-dx).max(0), (-dy).max(0));
            let (px, py) = (dx.max(0) + sx, dy.max(0) + sy);
            assert_eq!(
                surface.pixel(px, py),
                Some([sx as u8, sy as u8, 7, 200]),
                "{case}: retained rectangle origin"
            );
            if dx > 0 || dy > 0 {
                assert_eq!(
                    surface.pixel(dx.max(0) - 1, dy.max(0)),
                    Some([128, 128, 128, 0]),
                    "{case}: expanded border fill"
                );
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 18);
    let diff = evidence!("resize_id2_vectors_game_diff.flat.tsv");
    for (path, value) in &diff {
        if path.ends_with(".identical") {
            assert_eq!(value, "true", "{path}");
        }
    }
}

#[test]
fn space_in_id_is_the_classifier_error() {
    let mut state = state();
    state.create_group(&path::normalize(b"W0/", None, true).path);
    let params = |file: &[u8]| {
        vec![
            (
                std::rc::Rc::from("FILE"),
                EngineValue::Str(file.to_vec()),
                false,
            ),
            (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
            (std::rc::Rc::from("E"), EngineValue::Int(1), false),
        ]
    };
    for id in [b"W0/CG 1".as_slice(), b"W0/ ", b"a b/c"] {
        state.apply_cg_resolved(id, None, &params(b""));
        let path = path::normalize(id, None, false).path;
        assert!(!state.nodes.contains_key(&path), "{id:?}");
    }
    let errors: Vec<_> = state
        .diags
        .values()
        .filter(|d| d.code == error::code::LAYER_INVALID_ID)
        .collect();
    assert_eq!(errors.len(), 3, "{:?}", state.diags.keys());
    assert!(errors.iter().all(|d| d.count == 1));
    for id in [b"W0/\x81 ".as_slice(), b"CG 1"] {
        state.apply_cg_resolved(id, None, &params(b""));
        let path = path::normalize(id, None, false).path;
        assert!(state.nodes.contains_key(&path), "{id:?}");
    }
}
