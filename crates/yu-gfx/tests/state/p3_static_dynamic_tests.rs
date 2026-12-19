use yu_gfx::frame::Viewport;
use yu_gfx::layer::SizeU32;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::state::*;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;

pub const CGACT_KEYWORDS: &str = "ID ID2 ID3 ID4 Z2 SET SET2 SETSTR X Y X2 Y2 SX SY FX FY FX2 FY2 FSX FSY SIZE SIZE2 SIZE3 SIZE4 SIZE5 ROTATION ROTATION2 SAIDO MEIDO SEPIA MERGE MERGE2 TRANSITION TRANSITION2 XOR AND TRIM RESIZE AKARUSA MONO VERTICAL HORIZONTAL MOSAIC BLUR BLUR2 BLUR3 BLUR4 DIFFUSION RASTER RASTER2 RASTER3 REVERSE RECTPAINT RECTPAINT2 RECTPAINT3 WHIRLPOOL BNO TEXT COPY COPY2 SWAP SWAP2 TEXCOPY";
const CG_KEYWORDS: &str = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2";

pub fn table() -> ParamTable {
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

pub(super) fn state() -> GfxState {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(16, 16)));
    state.set_asset_size(b"img", SizeU32 { width: 2, height: 2 });
    state.set_asset_size(b"other", SizeU32 { width: 2, height: 2 });
    state
}
