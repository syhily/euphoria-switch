use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_test_support::repo_str;
use yu_test_support::soft::SoftRenderer;
use yu_test_support::soft::Surface;
use yu_test_support::soft::TextureStore;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::screen_copy_table;
use crate::screen_crop::patch_store;

pub(super) fn pixels_of(text: &str) -> Vec<u8> {
    text.split(';')
        .flat_map(|pixel| {
            let px: [u8; 4] = pixel
                .split(',')
                .map(|value| value.parse::<u8>().unwrap())
                .collect::<Vec<_>>()
                .try_into()
                .unwrap();
            [px[2], px[1], px[0], px[3]]
        })
        .collect()
}

#[test]
pub(super) fn cgact_pixels_match_0474_unicorn_vectors() {
    cgact_pixels_against_vectors(false);
}

#[test]
pub(super) fn gpu_cgact_pixels_match_0474_unicorn_vectors() {
    if !crate::gpu_adapter_available() {
        return;
    }
    cgact_pixels_against_vectors(true);
}

pub(super) fn cgact_pixels_against_vectors(gpu: bool) {
    let table = screen_copy_table();
    let mut cases = 0;
    for line in repo_str!("/reverse/evidence/cgact_pixels.tsv").lines() {
        if line.starts_with('#') || line.starts_with("case\t") {
            continue;
        }
        let mut fields = line.split('\t');
        let name = fields.next().unwrap();
        let layers = fields.next().unwrap();
        let command = fields.next().unwrap();
        let check = fields.next().unwrap();
        let width: u32 = fields.next().unwrap().parse().unwrap();
        let height: u32 = fields.next().unwrap().parse().unwrap();
        let expected = pixels_of(fields.next().unwrap());
        let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
        let mut events = Vec::new();
        let mut sizes = Vec::new();
        for layer in layers.split('|') {
            let mut parts = layer.split(':');
            let layer_name = parts.next().unwrap();
            let (lw, lh) = parts.next().unwrap().split_once('x').unwrap();
            let (lw, lh): (u32, u32) = (lw.parse().unwrap(), lh.parse().unwrap());
            let asset = format!("src-{layer_name}").into_bytes();
            store.insert_rgba(&asset, lw, lh, pixels_of(parts.next().unwrap()));
            sizes.push((asset.clone(), lw, lh));
            events.push(call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(layer_name.as_bytes().to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(asset)),
                ],
            ));
        }
        let cgact = call(
            1,
            "CGACT",
            command
                .split(' ')
                .map(|token| {
                    let (key, value) = token.split_once('=').unwrap();
                    let value = if key.starts_with("ID") {
                        Value::Str(value.as_bytes().to_vec())
                    } else {
                        Value::Int(value.parse().unwrap())
                    };
                    arg(&table, "CGACT", key, value)
                })
                .collect(),
        );

        let mut config = GfxConfig::new(Viewport::new(16, 16));
        config.clear = yu_gfx::Clear::explicit([0; 4]);
        let mut gfx = GfxState::new(table.clone(), config);
        gfx.assets.set_resident_assets(store.resident_assets());
        for (asset, lw, lh) in &sizes {
            gfx.set_asset_size(
                asset,
                SizeU32 {
                    width: *lw,
                    height: *lh,
                },
            );
        }
        for ev in &events {
            gfx.on_event(ev);
        }
        gfx.on_event(&(cgact));
        gfx.on_event(
            &(call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(check.as_bytes().to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(b"__probe".to_vec())),
                    arg(&table, "CGACT", "COPY2", Value::Int(1)),
                ],
            )),
        );
        let probe = yu_gfx::path::normalize(b"__probe", None, false).path;
        let yu_gfx::TextureRef::Snapshot(id) = gfx.tree.layer(&probe).unwrap().texture else {
            panic!("{name}: probe snapshot missing");
        };
        let image = if gpu {
            let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
                store,
                crate::test_gpu_context().expect("gpu adapter available"),
            )
            .unwrap();
            renderer.render_frame(&gfx.frame()).unwrap();
            renderer
                .read_snapshot(id)
                .unwrap_or_else(|| panic!("{name}: probe pixels"))
        } else {
            let mut renderer = SoftRenderer::new(store);
            renderer.render_frame(&gfx.frame());
            renderer
                .snapshot_surface_arc(id)
                .map_or_else(|| panic!("{name}: probe pixels"), |surface| (*surface).clone())
        };
        assert_eq!((image.width, image.height), (width, height), "{name}");
        assert_eq!(image.rgba, expected, "{name}");
        cases += 1;
    }
    assert_eq!(cases, 97);
}

#[test]
pub(super) fn soft_merge2_with_xy_only_runs_in_texture_pass() {
    let table = screen_copy_table();
    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
    let base_px = [160u8, 160, 160, 255].repeat(4);
    let thumb_px = [220u8, 40, 30, 255].repeat(4);
    store.insert_rgba(b"placeholder", 2, 2, base_px);
    store.insert_rgba(b"thumb", 2, 2, thumb_px);

    let mut config = GfxConfig::new(Viewport::new(8, 8));
    config.clear = yu_gfx::Clear::explicit([0; 4]);
    let mut gfx = GfxState::new(table.clone(), config);
    gfx.assets.set_resident_assets(store.resident_assets());
    for key in [b"placeholder".as_slice(), b"thumb"] {
        gfx.set_asset_size(key, SizeU32 { width: 2, height: 2 });
    }

    let act = |key, value| arg(&table, "CGACT", key, value);
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"THUMB".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(b"placeholder".to_vec())),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"SRC".to_vec())),
                arg(&table, "CG", "Z", Value::Int(1)),
                arg(&table, "CG", "E", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(b"thumb".to_vec())),
            ],
        ),
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"THUMB".to_vec())),
                act("AKARUSA", Value::Int(1)),
                act("SET", Value::Int(4)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"SRC".to_vec())),
                act("ID2", Value::Str(b"THUMB".to_vec())),
                act("MERGE2", Value::Int(1)),
                act("X", Value::Int(0)),
                act("Y", Value::Int(0)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"THUMB".to_vec())),
                act("ID2", Value::Str(b"__probe".to_vec())),
                act("COPY2", Value::Int(1)),
            ],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }

    let probe = yu_gfx::path::normalize(b"__probe", None, false).path;
    let yu_gfx::TextureRef::Snapshot(probe_id) = gfx.tree.layer(&probe).unwrap().texture else {
        panic!("probe snapshot missing");
    };
    let mut renderer = SoftRenderer::new(store);
    renderer.render_frame(&gfx.frame());
    let surface = renderer.snapshot_surface_arc(probe_id).expect("probe pixels");
    assert_eq!(
        surface.pixel(0, 0),
        Some([220, 40, 30, 255]),
        "MERGE2 X=0 Y=0 must blend the thumbnail in Soft texture passes"
    );
}

#[test]
pub(super) fn size4_zero_ratio_has_no_result() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut store = patch_store(&Surface::new(3, 3, [9, 8, 7, 255]));
    store.insert_rgba(
        b"size4-input",
        3,
        3,
        (0..9).flat_map(|i| [i + 1, i + 11, i + 21, i + 31]).collect(),
    );
    gfx.assets.set_resident_assets(store.resident_assets());
    gfx.set_asset_size(b"size4-input", SizeU32 { width: 3, height: 3 });
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(b"size4-input".to_vec())),
            ],
        ),
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CGACT", "SIZE4", Value::Int(4)),
                arg(&table, "CGACT", "SX", Value::Int(5)),
                arg(&table, "CGACT", "SY", Value::Int(4)),
            ],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    let path = yu_gfx::path::normalize(b"OUT", None, false).path;
    let before = gfx.layer_surface(&path);
    for ev in [
        VmEvent::FrameStart { frame: 2 },
        call(
            2,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CGACT", "SIZE2", Value::Int(1)),
                arg(&table, "CGACT", "SX", Value::Int(3)),
                arg(&table, "CGACT", "SY", Value::Int(3)),
            ],
        ),
        VmEvent::FrameEnd { frame: 2 },
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(gfx.layer_surface(&path), before);
    assert_eq!(
        gfx.query_info_with(
            "CGINFO",
            &[
                arg(&table, "CGINFO", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CGINFO", "SX", Value::Int(1)),
            ],
            None
        )
        .ok(),
        Some(Value::Int(3))
    );
}

pub(super) fn cgact_saido_state(set: i64) -> GfxState {
    let store = cgact_saido_store();
    let store = std::rc::Rc::new(std::cell::RefCell::new(store));
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(1, 1));
    config.clear = yu_gfx::Clear::explicit([0; 4]);
    let mut gfx = GfxState::new(table.clone(), config);
    let loader = std::rc::Rc::clone(&store);
    gfx.assets
        .set_asset_loader(move |key, kind| loader.borrow_mut().load_shared(key, kind));
    gfx.set_asset_size(b"saido-input", SizeU32 { width: 1, height: 1 });
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(b"saido-input".to_vec())),
            ],
        ),
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CGACT", "SAIDO", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(set)),
            ],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    gfx.retry_pending_ops();
    gfx
}

pub(super) fn cgact_saido_store() -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
    store.insert_rgba(b"saido-input", 1, 1, [250, 100, 10, 255].to_vec());
    store
}

pub(super) fn expected_saido_rgba(set: i64) -> Vec<u8> {
    match set {
        0 => vec![120, 120, 120, 255],
        32 => vec![152, 115, 92, 255],
        127 => vec![248, 100, 10, 255],
        128 => vec![250, 100, 10, 255],
        129 => vec![251, 99, 9, 255],
        200 | 255 | 256 => vec![254, 99, 6, 255],
        _ => unreachable!(),
    }
}

#[test]
pub(super) fn soft_cgact_saido_covers_full_set_domain() {
    let mut renderer = SoftRenderer::new(cgact_saido_store());
    for set in [0, 32, 127, 128, 129, 200, 255, 256] {
        let gfx = cgact_saido_state(set);
        assert_eq!(
            renderer.render_frame(&gfx.frame()).surface.rgba,
            expected_saido_rgba(set),
            "set={set}"
        );
    }
}

#[test]
pub(super) fn gpu_cgact_saido_covers_full_set_domain() {
    if !crate::gpu_adapter_available() {
        return;
    }
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        cgact_saido_store(),
        crate::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    for set in [0, 32, 127, 128, 129, 200, 255, 256] {
        let gfx = cgact_saido_state(set);
        assert_eq!(
            renderer.render_frame(&gfx.frame()).unwrap().surface.rgba,
            expected_saido_rgba(set),
            "set={set}"
        );
    }
}
