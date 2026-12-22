#![cfg(feature = "backend-wgpu")]

use std::rc::Rc;

use yu_format::script::yscm::CommandTable;
use yu_gfx::BlendMode;
use yu_gfx::CopyId;
use yu_gfx::CopyKind;
use yu_gfx::CopyRegion;
use yu_gfx::ImageAction;
use yu_gfx::LayerId;
use yu_gfx::LayerStatus;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::op::ImageOpInput;
use yu_gfx::path;
use yu_gfx::state::CopyOffsetPair;
use yu_gfx::state::GfxState;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::state::node::FrozenVersion;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;

use crate::support::try_test_renderer;

fn state(size: SizeU32) -> GfxState {
    let table = ParamTable::new(
        YscmTable::from_format(CommandTable {
            version: 474,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    GfxState::new(table, GfxConfig::new(Viewport::new(size.width, size.height)))
}

fn renderer() -> Option<yu_render::wgpu::WgpuRenderer> {
    let mut renderer = try_test_renderer()?;
    renderer.set_defer_snapshots(false);
    Some(renderer)
}

fn setup_group_copy(state: &mut GfxState, size: SizeU32, group_name: &str, dest_name: &str) -> LayerId {
    let group = path::normalize(group_name.as_bytes(), None, false).path;
    state.create_group(&group);
    {
        let node = state.nodes.get_mut(&group).unwrap();
        let layer = Rc::make_mut(&mut node.layer);
        layer.status = LayerStatus::Executable;
        layer.texture_status = LayerStatus::Executable;
        layer.kind = yu_gfx::layer::LayerKind::Group { size: Some(size) };
    }
    for (idx, (rgba, alpha, blend)) in [
        ([30u8, 60, 120, 255], 256i64, BlendMode::Normal),
        ([200u8, 80, 40, 190], 173, BlendMode::Normal),
        ([90u8, 40, 220, 160], 140, BlendMode::Add),
    ]
    .into_iter()
    .enumerate()
    {
        let child = path::normalize(format!("{group_name}C{idx}").as_bytes(), None, false).path;
        let tex = Rc::new(yu_gfx::surface::Texture {
            width: size.width,
            height: size.height,
            rgba: (0..size.width * size.height)
                .flat_map(|p| {
                    let x = (p % size.width) as u8;
                    let y = (p / size.width) as u8;
                    [
                        rgba[0].wrapping_add(x * 3),
                        rgba[1].wrapping_add(y * 5),
                        rgba[2],
                        rgba[3],
                    ]
                })
                .collect(),
        });
        let frozen = CopyId(state.next_copy());
        state.frozen_pixels.insert(
            frozen,
            FrozenVersion {
                owner: child.clone(),
                surface: yu_gfx::FrozenSurface::Asset(
                    yu_gfx::FrozenAsset::from_pixels(Rc::from(format!("{group_name}{idx}").as_bytes()), tex).unwrap(),
                ),
                tinted_glyph: false,
            },
        );
        state.create_image(&child, TextureRef::Snapshot(frozen), Some(size));
        {
            let node = state.nodes.get_mut(&child).unwrap();
            let layer = Rc::make_mut(&mut node.layer);
            layer.status = LayerStatus::Executable;
            layer.texture_status = LayerStatus::Executable;
            layer.z = 10 + idx as i64;
            layer.alpha = alpha as i16;
            layer.blend = blend;
        }
    }

    let dest = path::normalize(dest_name.as_bytes(), None, false).path;
    state.create_image(&dest, TextureRef::None, Some(size));
    state.cgact_copy(
        CopyKind::Copy,
        &group,
        &dest,
        CopyOffsetPair {
            x: None,
            y: None,
            x2: None,
            y2: None,
        },
    );
    dest
}

fn snapshot_of(state: &GfxState, dest: &LayerId) -> (CopyId, yu_gfx::FrozenSurface) {
    let TextureRef::Snapshot(id) = state.layer(dest).unwrap().texture else {
        panic!("expected snapshot");
    };
    (id, state.frozen_surface(id).unwrap().clone())
}

fn apply_mid(state: &mut GfxState, size: SizeU32, tag: &str, blue_alpha: u8, dest: &LayerId) {
    let mask_id = path::normalize(tag.as_bytes(), None, false).path;
    state.create_image(&mask_id, TextureRef::SolidBlack1x1, Some(size));
    {
        let node = state.nodes.get_mut(&mask_id).unwrap();
        let l = Rc::make_mut(&mut node.layer);
        l.fill = Some([0, 0, blue_alpha, 255]);
        l.texture_status = LayerStatus::Executable;
    }
    apply_cg_named_test(
        state,
        dest.as_bytes(),
        None,
        &[(
            std::rc::Rc::from("MID"),
            EngineValue::Str(tag.as_bytes().to_vec()),
            false,
        )],
    );
}

fn cgact_paint(
    state: &mut GfxState,
    dest: &LayerId,
    action: ImageAction,
    name: &str,
    set: i64,
    region: [Option<f64>; 4],
) {
    state.cgact_image(ImageOpInput {
        name,
        action,
        source: dest.clone(),
        target: None,
        set: Some(EngineValue::Int(set)),
        set2: None,
        set_str: None,
        sx: None,
        sy: None,
        x: region[0],
        y: region[1],
        x2: region[2],
        y2: region[3],
        region_from_fixed: false,
    });
}

fn render_and_check_deferred(
    renderer: &mut yu_render::wgpu::WgpuRenderer,
    state: &GfxState,
    target_id: CopyId,
    target_surface: &yu_gfx::FrozenSurface,
) {
    assert!(
        target_surface.pending_depth() > 0,
        "precondition: Deferred unmaterialized on CPU"
    );
    let mut frame = state.frame();
    let mut pass = crate::support::copy(900);
    let yu_gfx::Op::Copy(op) = &mut pass.ops[0] else {
        unreachable!()
    };
    op.source_texture = Some(TextureRef::Snapshot(target_id));
    op.region = CopyRegion::Full;
    frame.passes.push(pass);

    renderer.render_frame(&frame).unwrap();

    assert!(
        target_surface.pending_depth() > 0,
        "GPU render must not materialize the CPU Deferred"
    );
    let snapshot = renderer.read_snapshot(target_id).unwrap();
    assert!(
        target_surface.pending_depth() > 0,
        "CPU Deferred still unmaterialized before to_texture"
    );
    let expected = target_surface.to_texture();
    assert_eq!(target_surface.pending_depth(), 0);
    assert_eq!((snapshot.width, snapshot.height), (expected.width, expected.height));
    assert_eq!(snapshot.rgba, expected.rgba, "GPU materialized pixels differ from CPU");
}

fn render_and_check_surface(
    renderer: &mut yu_render::wgpu::WgpuRenderer,
    state: &GfxState,
    target_id: CopyId,
    target_surface: &yu_gfx::FrozenSurface,
) {
    let mut frame = state.frame();
    let mut pass = crate::support::copy(903);
    let yu_gfx::Op::Copy(op) = &mut pass.ops[0] else {
        unreachable!()
    };
    op.source_texture = Some(TextureRef::Snapshot(target_id));
    op.region = CopyRegion::Full;
    frame.passes.push(pass);
    renderer.render_frame(&frame).unwrap();
    let expected = target_surface.to_texture();
    let snapshot = renderer.read_snapshot(target_id).unwrap();
    assert_eq!((snapshot.width, snapshot.height), (expected.width, expected.height));
    assert_eq!(snapshot.rgba, expected.rgba);
}

pub(crate) fn apply_cg_named_test(
    state: &mut GfxState,
    id: &[u8],
    idno: Option<i64>,
    params: &[(std::rc::Rc<str>, yu_gfx::layer::EngineValue, bool)],
) {
    let mut args = Vec::with_capacity(params.len());
    for (name, value, offset) in params {
        let slot = state
            .cg_names
            .iter()
            .position(|n| n.as_deref().is_some_and(|s| s == name.as_ref()))
            .unwrap_or_else(|| {
                state.cg_names.push(Some(name.clone()));
                state.cg_names.len() - 1
            });
        let val = match value {
            yu_gfx::layer::EngineValue::Int(i) => yu_model::value::Value::Int(*i),
            yu_gfx::layer::EngineValue::Float(f) => yu_model::value::Value::Float(*f),
            yu_gfx::layer::EngineValue::Str(s) => yu_model::value::Value::Str(s.clone()),
        };
        let mut a = yu_model::event::ArgValue::new(u8::try_from(slot).expect("slot fits u8"), val);
        a.offset = *offset;
        args.push(a);
    }
    state.apply_cg_parts(id, idno, &args, 0, None, None);
}

#[test]
fn gpu_composites_deferred_snapshot_with_paint_patches_without_cpu_bake() {
    let size = SizeU32 { width: 16, height: 12 };

    {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let mut state = state(size);
        let dest = setup_group_copy(&mut state, size, "SINGLE/", "SINGLE_DST");
        let (target_id, target_surface) = snapshot_of(&state, &dest);
        let yu_gfx::FrozenSurface::Asset(asset) = &target_surface else {
            panic!("expected asset");
        };
        assert!(target_surface.pending_depth() > 0);
        let plan = asset.unmaterialized_composite_plan().expect("plan");
        assert!(plan.paints.is_empty());
        assert!(!plan.layers.is_empty());

        render_and_check_deferred(&mut renderer, &state, target_id, &target_surface);
        assert_eq!(asset.unmaterialized_composite_plan(), None);
    }

    {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let mut state = state(size);
        let dest = setup_group_copy(&mut state, size, "PATCH/", "PATCH_DST");

        apply_mid(&mut state, size, "PMSK1", 17, &dest);
        cgact_paint(
            &mut state,
            &dest,
            ImageAction::RectPaint2,
            "RECTPAINT2",
            201,
            [None, None, None, None],
        );
        apply_mid(&mut state, size, "PMSK2", 91, &dest);
        cgact_paint(
            &mut state,
            &dest,
            ImageAction::RectPaint2,
            "RECTPAINT2",
            64,
            [None, None, None, None],
        );

        let (target_id, target_surface) = snapshot_of(&state, &dest);
        let yu_gfx::FrozenSurface::Asset(asset) = &target_surface else {
            panic!("expected asset");
        };
        assert!(target_surface.pending_depth() > 0);
        let plan = asset.unmaterialized_composite_plan().expect("plan");
        assert_eq!(
            plan.paints,
            vec![
                (true, [0, 0, 0, 17], None),
                (true, [0, 0, 0, 201], None),
                (true, [0, 0, 0, 91], None),
                (true, [0, 0, 0, 64], None),
            ]
        );
        assert!(target_surface.pending_depth() > 0);

        render_and_check_deferred(&mut renderer, &state, target_id, &target_surface);
        assert_eq!(asset.unmaterialized_composite_plan(), None);
    }

    {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let mut state = state(size);
        let dest = setup_group_copy(&mut state, size, "COLOR/", "COLOR_DST");
        apply_mid(&mut state, size, "CMSK1", 37, &dest);
        cgact_paint(
            &mut state,
            &dest,
            ImageAction::RectPaint3,
            "RECTPAINT3",
            0x80402010,
            [None, None, None, None],
        );
        let (target_id, target_surface) = snapshot_of(&state, &dest);
        assert_eq!(
            target_surface.pending_depth(),
            0,
            "full Color paint collapses to solid Fill"
        );
        render_and_check_surface(&mut renderer, &state, target_id, &target_surface);
    }

    {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let mut state = state(size);
        let dest = setup_group_copy(&mut state, size, "LOCAL/", "LOCAL_DST");
        cgact_paint(
            &mut state,
            &dest,
            ImageAction::RectPaint2,
            "RECTPAINT2",
            93,
            [Some(2.0), Some(3.0), Some(7.0), Some(8.0)],
        );
        let (target_id, target_surface) = snapshot_of(&state, &dest);
        render_and_check_surface(&mut renderer, &state, target_id, &target_surface);
    }

    {
        use yu_gfx::TextureFilter;
        use yu_gfx::surface::composite::Composite;
        use yu_gfx::surface::composite::CompositeLayerInput;
        use yu_gfx::surface::composite::PendingCache;

        for (case_idx, take_n) in [5usize].into_iter().enumerate() {
            let Some(mut renderer) = renderer() else {
                return;
            };
            let mut state = state(size);
            let group_tag = format!("IN{case_idx}/");
            let inner_dest = setup_group_copy(&mut state, size, &group_tag, &format!("IN{case_idx}_DST"));
            let (_, inner_surface) = snapshot_of(&state, &inner_dest);
            assert!(inner_surface.pending_depth() > 0);

            let mut outer = Composite::new(size, [10, 20, 30, 255]);
            for (x, y, alpha, blend, pixel_alpha) in [
                (-3i64, 2i64, 220i16, BlendMode::Normal, true),
                (5, -4, 190, BlendMode::Multiply, false),
                (1, 1, 256, BlendMode::Screen, true),
                (9, 6, 137, BlendMode::Normal, false),
                (0, 0, 64, BlendMode::Add, true),
            ]
            .into_iter()
            .take(take_n)
            {
                let layer = yu_gfx::Layer {
                    alpha,
                    blend,
                    ..Default::default()
                };
                outer
                    .push(CompositeLayerInput {
                        surface: inner_surface.clone(),
                        extent: size,
                        x,
                        y,
                        layer: &layer,
                        pixel_alpha,
                        filters: TextureFilter::unknown(),
                        transition: None,
                    })
                    .unwrap();
            }
            let outer_surface = outer.finish(&PendingCache::default()).unwrap();
            assert!(outer_surface.pending_depth() > 0);
            let outer_id = CopyId(state.next_copy());
            state.frozen_pixels.insert(
                outer_id,
                FrozenVersion {
                    owner: LayerId::new(b":/W0/OUTER_NESTED"),
                    surface: outer_surface.clone(),
                    tinted_glyph: false,
                },
            );

            render_and_check_deferred(&mut renderer, &state, outer_id, &outer_surface);
            assert_eq!(outer_surface.pending_depth(), 0);
        }
    }
}

#[test]
fn gpu_composites_empty_file_canvas_and_fills_match_cpu_without_retaining_assets() {
    use yu_gfx::TextureFilter;
    use yu_gfx::surface::composite::Composite;
    use yu_gfx::surface::composite::CompositeLayerInput;
    use yu_gfx::surface::composite::PendingCache;

    let size = SizeU32 { width: 48, height: 32 };
    let mut state = state(size);
    apply_cg_named_test(
        &mut state,
        b"CANVAS",
        None,
        &[
            (std::rc::Rc::from("FILE"), EngineValue::Str(Vec::new()), false),
            (std::rc::Rc::from("SX"), EngineValue::Int(32), false),
            (std::rc::Rc::from("SY"), EngineValue::Int(24), false),
            (std::rc::Rc::from("E"), EngineValue::Int(1), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
        ],
    );
    let canvas_id = path::normalize(b"CANVAS", None, false).path;
    let canvas_surface = state.layer_surface(&canvas_id).expect("FILE='' canvas surface");

    for case_idx in 0..2 {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let mut composite = Composite::new(size, [12, 34, 56, 255]);
        let layer = yu_gfx::Layer {
            alpha: 211,
            blend: BlendMode::Normal,
            ..Default::default()
        };
        composite
            .push(CompositeLayerInput {
                surface: canvas_surface.clone(),
                extent: SizeU32 { width: 32, height: 24 },
                x: 3,
                y: 5,
                layer: &layer,
                pixel_alpha: false,
                filters: TextureFilter::unknown(),
                transition: None,
            })
            .unwrap();
        let layer2 = yu_gfx::Layer {
            alpha: 160,
            blend: BlendMode::Normal,
            ..Default::default()
        };
        composite
            .push(CompositeLayerInput {
                surface: {
                    let fid = LayerId::new(b":/W0/SOLID_FILL2");
                    state.create_image(&fid, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 20, height: 16 }));
                    Rc::make_mut(&mut state.nodes.get_mut(&fid).unwrap().layer).fill = Some([240, 30, 80, 255]);
                    state.layer_surface(&fid).unwrap()
                },
                extent: SizeU32 { width: 20, height: 16 },
                x: 15,
                y: 9,
                layer: &layer2,
                pixel_alpha: false,
                filters: TextureFilter::unknown(),
                transition: None,
            })
            .unwrap();
        let surface = composite.finish(&PendingCache::default()).unwrap();
        if case_idx == 0 {
            let yu_gfx::FrozenSurface::Asset(asset) = &surface else {
                unreachable!()
            };
            assert!(asset.unmaterialized_composite_plan().is_some());
            assert!(surface.pending_depth() > 0);
        }
        assert!(
            surface.pending_depth() > 0,
            "case {case_idx} stays deferred before render"
        );
        let outer_id = CopyId(state.next_copy());
        state.frozen_pixels.insert(
            outer_id,
            FrozenVersion {
                owner: LayerId::new(format!(":/W0/CANVAS_OUT_{case_idx}").into_bytes()),
                surface: surface.clone(),
                tinted_glyph: false,
            },
        );
        render_and_check_deferred(&mut renderer, &state, outer_id, &surface);
        let expected = surface.to_texture();
        for _ in 0..3 {
            render_and_check_surface(&mut renderer, &state, outer_id, &surface);
        }
        assert_eq!(surface.to_texture().rgba, expected.rgba);
    }
}
