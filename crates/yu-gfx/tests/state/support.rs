use std::rc::Rc;

use yu_gfx::frame::CompositorFrame;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::ImageAction;
use yu_gfx::op::ImageOp;
use yu_gfx::op::Op;
use yu_gfx::op::OpStatus;
use yu_gfx::pass::PassTarget;
use yu_gfx::state::GfxState;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;

pub(crate) fn state() -> GfxState {
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

pub(crate) fn add(state: &mut GfxState, name: &str, alpha: i16, z: i64) -> LayerId {
    let id = LayerId::new(format!(":/W0/{name}").into_bytes());
    state.create_image(&id, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 8, height: 8 }));
    let layer = Rc::make_mut(&mut state.nodes.get_mut(&id).expect("layer").layer);
    layer.alpha = alpha;
    layer.z = z;
    state.invalidate_order(&id);
    id
}

pub(crate) fn screen_layer_ids(frame: &CompositorFrame) -> Vec<String> {
    let screen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Screen)
        .expect("the screen pass");
    screen
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::Layer(layer) => Some(layer.id.display()),
            _ => None,
        })
        .collect()
}

pub(crate) fn snapshot_image_op(seq: u64, source: &LayerId, snapshot: CopyId) -> ImageOp {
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
