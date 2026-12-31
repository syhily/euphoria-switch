use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_test_support::repo_str;
use yu_test_support::soft::SoftRenderer;
use yu_test_support::soft::TextureStore;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::cgact_transition_composite::TRANSITION_SOURCES;
use crate::cgact_transition_variant::cgact_transition_variant_state;
use crate::screen_copy_table;

pub(super) fn cgact_transition_store() -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
    store.insert_rgba(b"transition-a", 1, 1, [0, 0, 255, 255].to_vec());
    store.insert_rgba(b"transition-b", 1, 1, [255, 0, 0, 255].to_vec());
    store.insert_rgba(b"transition-a2", 2, 1, [0, 0, 255, 255, 91, 92, 93, 94].to_vec());
    store.insert_rgba(b"transition-b2", 2, 1, [255, 0, 0, 255, 81, 82, 83, 84].to_vec());
    store.insert_rgba(b"transition-target", 1, 1, [17, 23, 31, 255].to_vec());
    store
}

pub(super) fn cgact_transition_state(set: i64, anchored: bool) -> GfxState {
    cgact_transition_state_sized(set, anchored, 1)
}

pub(super) fn cgact_transition_state_sized(set: i64, anchored: bool, target_width: u32) -> GfxState {
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(target_width, 1));
    config.clear = yu_gfx::Clear::explicit([9, 11, 13, 255]);
    let mut gfx = GfxState::new(table.clone(), config);
    let mut store = cgact_transition_store();
    for (key, pixel) in [
        (b"transition-a".as_slice(), [0, 0, 255, 255]),
        (b"transition-b", [255, 0, 0, 255]),
        (b"transition-target", [17, 23, 31, 255]),
    ] {
        store.insert_rgba(key, target_width, 1, pixel.repeat(target_width as usize));
    }
    crate::attach_store(&mut gfx, store);
    for ((id, file), e) in [
        ((b"A".as_slice(), b"transition-a".as_slice()), 0),
        ((b"B".as_slice(), b"transition-b".as_slice()), 0),
        ((b"OUT".as_slice(), b"transition-target".as_slice()), 1),
    ] {
        gfx.set_asset_size(
            file,
            SizeU32 {
                width: target_width,
                height: 1,
            },
        );
        gfx.on_event(
            &(call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                    arg(&table, "CG", "E", Value::Int(e)),
                ],
            )),
        );
    }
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
        VmEvent::FrameStart { frame: 1 },
        call(1, "CGACT", args),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    gfx.retry_pending_ops();
    gfx
}

#[derive(Clone, Copy, Debug)]
pub(super) enum TransitionSource {
    Asset,
    Copy,
    Crop,
    Fill,
    Text,
    Group,
    Screen,
}

pub(super) fn expected_transition_rgba_for(_source: TransitionSource, set: i64, _gpu: bool) -> Vec<u8> {
    expected_transition_rgba(set)
}

pub(super) fn expected_transition_rgba(set: i64) -> Vec<u8> {
    let text = repo_str!("/reverse/evidence/cpu_blend_transition.tsv");
    for line in text.lines().skip(1).filter(|line| !line.is_empty()) {
        let mut columns = line.split('\t');
        let pair: u8 = columns.next().unwrap().parse().unwrap();
        let width: u32 = columns.next().unwrap().parse().unwrap();
        let t: i64 = columns.next().unwrap().parse().unwrap();
        if pair == 0 && width == 1 && t == set {
            return columns.next().unwrap().split(',').map(|v| v.parse().unwrap()).collect();
        }
    }
    panic!("no 1x1 transition evidence for T={set}");
}

#[test]
pub(super) fn soft_cgact_transition_matches_0474_vectors() {
    let mut renderer = SoftRenderer::new(cgact_transition_store());
    for set in [63, 127, 200] {
        for source in TRANSITION_SOURCES {
            for anchored in [false, true] {
                renderer.reset();
                let gfx = cgact_transition_variant_state(set, anchored, source);
                assert_eq!(
                    renderer.render_frame(&gfx.frame()).surface.rgba,
                    expected_transition_rgba_for(source, set, false),
                    "set={set} source={source:?} anchored={anchored}"
                );
            }
        }
    }
}

#[test]
pub(super) fn gpu_cgact_transition_matches_0474_vectors() {
    if !crate::gpu_adapter_available() {
        return;
    }
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        cgact_transition_store(),
        crate::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    for set in [63, 127, 200] {
        for source in TRANSITION_SOURCES {
            for anchored in [false, true] {
                renderer.reset();
                let gfx = cgact_transition_variant_state(set, anchored, source);
                assert_eq!(
                    renderer.render_frame(&gfx.frame()).unwrap().surface.rgba,
                    expected_transition_rgba_for(source, set, true),
                    "set={set} source={source:?} anchored={anchored}"
                );
            }
        }
    }
    renderer.reset();
    let gfx = cgact_transition_state_sized(127, false, 2);
    assert_eq!(
        renderer.render_frame(&gfx.frame()).unwrap().surface.rgba,
        [128, 0, 128, 255].repeat(2),
        "even target rows keep the paired pavgb midpoint"
    );
}
