use std::sync::Arc;

use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::Op;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::Texture;
use yu_render::soft::TextureStore;
use yu_render::soft::png;
use yu_test_support::evidence;
use yu_test_support::repo_bytes;
use yu_test_support::repo_str;
use yu_vfs::SharedMem;
use yu_vm::event::CapturedImage;
mod blend_pixels;
mod cgact_filters;
mod cgact_rotation;
mod cgact_transition;
mod cgact_transition_composite;
mod cgact_transition_variant;
mod compositor_oracle;
mod deferred_ops;
mod frozen_groups;
mod glyph_copy;
mod glyph_helpers;
mod image_glyph_freeze;
mod masked_transition;
mod matrix;
mod page_clear;
mod pending_ea;
mod plain_text_freeze;
mod prefetch_retry;
mod repaint;
mod resident_copy;
mod same_frame_copy;
mod screen_copy_source;
mod screen_crop;
mod screen_group_ops;
mod screen_scale;
mod solid_canvas;

use std::cell::RefCell;
use std::rc::Rc;

use yu_engine::capture::*;
use yu_format::script::yscm::Arg as FmtArg;
use yu_format::script::yscm::Command as FmtCommand;
use yu_format::script::yscm::CommandTable;
use yu_gfx::GfxConfig;
use yu_gfx::ParamTable;
use yu_gfx::Viewport;
use yu_vfs::Codec;
use yu_vfs::MemSource;
use yu_vm::event::ArgValue;
use yu_vm::event::Domain;
use yu_vm::event::VmEvent;
use yu_vm::tables::YscmTable;
use yu_vm::value::Value;

struct FakeSource {
    calls: Rc<RefCell<u32>>,
}

impl yu_render::core::SnapshotSource for FakeSource {
    fn read(&mut self, id: CopyId) -> Option<Surface> {
        *self.calls.borrow_mut() += 1;
        (id.0 == 7).then(|| Surface::new(2, 2, [1, 2, 3, 255]))
    }
}

struct ScreenSource {
    surface: Option<Surface>,
    calls: Rc<RefCell<u32>>,
}

impl yu_render::core::SnapshotSource for ScreenSource {
    fn read(&mut self, _id: CopyId) -> Option<Surface> {
        None
    }

    fn read_screen(&mut self) -> Option<Surface> {
        *self.calls.borrow_mut() += 1;
        self.surface.clone()
    }
}

fn command(name: &str, params: &[&str]) -> FmtCommand {
    FmtCommand {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|p| FmtArg {
                name: (*p).into(),
                flag: u8::from(matches!(*p, "ID" | "ID2" | "FILE")),
                kind: 0,
            })
            .collect(),
    }
}

fn screen_copy_table() -> ParamTable {
    let fmt = CommandTable {
        version: 495,
        commands: vec![
            command(
                "CG",
                &[
                    "ID", "IDNO", "FILE", "Z", "A", "SX", "SY", "MODE", "TID", "T", "TA", "E", "MID", "X", "Y", "FBX",
                    "FBY",
                ],
            ),
            command(
                "CGACT",
                &[
                    "ID",
                    "ID2",
                    "ID3",
                    "COPY",
                    "COPY2",
                    "RECTPAINT3",
                    "RECTPAINT",
                    "RECTPAINT2",
                    "SET",
                    "X",
                    "Y",
                    "X2",
                    "Y2",
                    "HORIZONTAL",
                    "VERTICAL",
                    "REVERSE",
                    "MEIDO",
                    "SAIDO",
                    "AKARUSA",
                    "ROTATION",
                    "TRANSITION",
                    "MERGE",
                    "MERGE2",
                    "SWAP2",
                    "SIZE",
                    "SIZE2",
                    "SIZE4",
                    "SX",
                    "SY",
                    "FX",
                    "FY",
                    "FX2",
                    "FY2",
                    "FSX",
                    "FSY",
                    "RESIZE",
                    "TEXT",
                    "SETSTR",
                ],
            ),
            command("CGEND", &["ID"]),
            command("CGINFO", &["ID", "COLOR", "MFILE", "SX", "SY", "E", "A", "SET", "SET2"]),
        ],
        messages: Vec::new(),
        key_table: Box::new([0u8; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    ParamTable::new(YscmTable::from_format(fmt).expect("synthetic yscm"))
}

fn slot(table: &ParamTable, cmd: &str, name: &str) -> u8 {
    table
        .params(cmd)
        .expect("command")
        .iter()
        .position(|p| p.name == name)
        .map(|i| u8::try_from(i).expect("slot"))
        .expect("param")
}

fn arg(table: &ParamTable, cmd: &str, name: &str, value: Value) -> ArgValue {
    ArgValue::new(slot(table, cmd, name), value)
}

fn call(frame: u64, name: &str, args: Vec<ArgValue>) -> VmEvent {
    VmEvent::DomainCall {
        frame,
        domain: Domain::Graphics,
        name: name.into(),
        args,
        script: None,
        pc: None,
    }
}
