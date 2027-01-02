use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::path;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::state::node::FrozenVersion;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

pub(crate) const CGACT_KEYWORDS: &str = "ID ID2 ID3 ID4 Z2 SET SET2 SETSTR X Y X2 Y2 SX SY FX FY FX2 FY2 FSX FSY SIZE SIZE2 SIZE3 SIZE4 SIZE5 ROTATION ROTATION2 SAIDO MEIDO SEPIA MERGE MERGE2 TRANSITION TRANSITION2 XOR AND TRIM RESIZE AKARUSA MONO VERTICAL HORIZONTAL MOSAIC BLUR BLUR2 BLUR3 BLUR4 DIFFUSION RASTER RASTER2 RASTER3 REVERSE RECTPAINT RECTPAINT2 RECTPAINT3 WHIRLPOOL BNO TEXT COPY COPY2 SWAP SWAP2 TEXCOPY";
const CG_KEYWORDS: &str = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2";

pub(crate) fn table() -> ParamTable {
    let command = |name: &str, words: &str| {
        let params: Vec<&str> = words.split(' ').collect();
        yu_format::script::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::script::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "FILE" | "RID" | "MID" | "TID")),
                    kind: 0,
                })
                .collect(),
        }
    };
    ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![command("CG", CG_KEYWORDS), command("CGACT", CGACT_KEYWORDS)],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

pub(crate) fn state() -> GfxState {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(16, 16)));
    state.set_asset_size(b"img", SizeU32 { width: 2, height: 2 });
    state.set_asset_size(b"other", SizeU32 { width: 2, height: 2 });
    state
}

pub(crate) fn layer_path(name: &str) -> LayerId {
    path::normalize(name.as_bytes(), None, false).path
}

pub(crate) fn parse_command(command: &str) -> Vec<(String, Value)> {
    command
        .split_whitespace()
        .map(|token| {
            let (key, value) = token.split_once('=').expect("KEY=value");
            let parsed = if matches!(key, "ID" | "ID2") {
                Value::Str(value.as_bytes().to_vec())
            } else {
                let n: i64 = value.parse().expect("integer command value");
                Value::Int(n)
            };
            (key.to_string(), parsed)
        })
        .collect()
}

pub(crate) fn setup_dispatch_state() -> (GfxState, LayerId, LayerId) {
    let mut st = state();
    let a = layer_path("A");
    let b = layer_path("B");
    let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"A".as_slice());
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for i in 0..16u8 {
        rgba.extend_from_slice(&[30 + i, 20 + i, 10 + i, 40 + i]);
    }
    let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
        width: 4,
        height: 4,
        rgba,
    });
    let surface = yu_gfx::FrozenSurface::Asset(
        yu_gfx::FrozenAsset::from_pixels(key, std::rc::Rc::clone(&pixels)).expect("gradient asset"),
    );
    let initial = CopyId(st.surfaces.next_copy());
    st.surfaces.frozen_pixels.insert(
        initial,
        FrozenVersion {
            owner: a.clone(),
            surface,
            tinted_glyph: false,
        },
    );
    st.create_image(&a, TextureRef::Snapshot(initial), Some(SizeU32 { width: 4, height: 4 }));
    st.create_image(&b, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 4, height: 4 }));
    Rc::make_mut(&mut st.tree.nodes.get_mut(&b).unwrap().layer).fill = Some([50, 100, 200, 255]);
    (st, a, b)
}

pub(crate) fn bgra(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    rgba
}
