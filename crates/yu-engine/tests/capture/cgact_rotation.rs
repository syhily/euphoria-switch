use yu_format::Codec;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Texture;
use yu_render::soft::TextureStore;
use yu_test_support::repo_str;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

pub(super) fn rotation_cases() -> Vec<(Texture, i64, Vec<u8>)> {
    let mut cases = Vec::new();
    for line in repo_str!("/reverse/evidence/rotation_vectors.tsv").lines() {
        if line.starts_with('#') || line.starts_with("width\t") {
            continue;
        }
        let mut fields = line.split('\t');
        let width = fields.next().unwrap().parse::<u32>().unwrap();
        let height = fields.next().unwrap().parse::<u32>().unwrap();
        let angle = fields.next().unwrap().parse::<i64>().unwrap();
        let input = Texture {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|i| [i as u8 + 1, i as u8 + 11, i as u8 + 21, i as u8 + 31])
                .collect(),
        };
        let expected: Vec<_> = fields
            .next()
            .unwrap()
            .split(' ')
            .flat_map(|value| {
                let index = value.parse::<i64>().unwrap();
                match index {
                    -1 => [204; 4],
                    0 => [0; 4],
                    _ => {
                        let i = (index - 1) as usize * 4;
                        [input.rgba[i], input.rgba[i + 1], input.rgba[i + 2], input.rgba[i + 3]]
                    }
                }
            })
            .collect();
        cases.push((input, angle, expected));
    }
    assert_eq!(cases.len(), 4380);
    cases
}

pub(super) fn rotation_input_name(width: u32, height: u32) -> Vec<u8> {
    format!("rotation-input-{width}x{height}").into_bytes()
}

pub(super) fn rotation_store(cases: &[(Texture, i64, Vec<u8>)]) -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    let mut sizes = Vec::new();
    for (input, _, _) in cases {
        let size = (input.width, input.height);
        if !sizes.contains(&size) {
            sizes.push(size);
            store.insert_rgba(&rotation_input_name(size.0, size.1), size.0, size.1, input.rgba.clone());
        }
    }
    store
}

pub(super) fn cgact_rotation_state(input: &Texture, angle: i64, assets: &yu_gfx::ResidentAssets) -> (GfxState, CopyId) {
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(input.width, input.height));
    config.clear = yu_gfx::Clear::explicit([0; 4]);
    let name = rotation_input_name(input.width, input.height);
    let mut gfx = GfxState::new(table.clone(), config);
    gfx.set_resident_assets(assets.clone());
    gfx.set_asset_size(
        &name,
        SizeU32 {
            width: input.width,
            height: input.height,
        },
    );
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(name)),
            ],
        ),
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CGACT", "ROTATION", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(angle)),
            ],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    assert!(gfx.images().is_empty(), "rotation must publish at command time");
    let layer = gfx.layer(&yu_gfx::path::normalize(b"OUT", None, false).path).unwrap();
    assert_eq!(layer.alpha_aware, angle % 180 != 0);
    let TextureRef::Snapshot(id) = layer.texture else {
        panic!("rotation must publish a frozen snapshot");
    };
    (gfx, id)
}

#[test]
pub(super) fn soft_cgact_rotation_matches_unicorn_vectors() {
    let cases = rotation_cases();
    let store = rotation_store(&cases);
    let assets = store.resident_assets();
    let mut renderer = SoftRenderer::new(store);
    for (input, angle, expected) in cases {
        renderer.reset();
        let (gfx, id) = cgact_rotation_state(&input, angle, &assets);
        renderer.render_frame(&gfx.frame());
        assert_eq!(
            renderer.snapshot_surface(id).unwrap().rgba,
            expected,
            "size={}x{} angle={angle}",
            input.width,
            input.height
        );
    }
}

#[test]
pub(super) fn gpu_cgact_rotation_matches_unicorn_vectors() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let cases = rotation_cases();
    let store = rotation_store(&cases);
    let assets = store.resident_assets();
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    for (input, angle, expected) in cases {
        renderer.reset();
        let (gfx, id) = cgact_rotation_state(&input, angle, &assets);
        renderer.render_frame(&gfx.frame()).unwrap();
        assert_eq!(
            renderer.read_snapshot(id).unwrap().rgba,
            expected,
            "size={}x{} angle={angle}",
            input.width,
            input.height
        );
    }
}
