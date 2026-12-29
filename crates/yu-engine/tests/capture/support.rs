use std::cell::RefCell;
use std::rc::Rc;

use yu_format::script::yscm::Arg as FmtArg;
use yu_format::script::yscm::Command as FmtCommand;
use yu_format::script::yscm::CommandTable;
use yu_gfx::CopyId;
use yu_gfx::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::soft::Surface;

pub(crate) struct FakeSource {
    pub(crate) calls: Rc<RefCell<u32>>,
}

impl yu_render::core::SnapshotSource for FakeSource {
    fn read(&mut self, id: CopyId) -> Option<Surface> {
        *self.calls.borrow_mut() += 1;
        (id.0 == 7).then(|| Surface::new(2, 2, [1, 2, 3, 255]))
    }
}

pub(crate) struct ScreenSource {
    pub(crate) surface: Option<Surface>,
    pub(crate) calls: Rc<RefCell<u32>>,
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

pub(crate) fn command(name: &str, params: &[&str]) -> FmtCommand {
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

pub(crate) fn screen_copy_table() -> ParamTable {
    let fmt = CommandTable {
        version: 474,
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

pub(crate) fn slot(table: &ParamTable, cmd: &str, name: &str) -> u8 {
    table
        .params(cmd)
        .expect("command")
        .iter()
        .position(|p| p.name == name)
        .map(|i| u8::try_from(i).expect("slot"))
        .expect("param")
}

pub(crate) fn arg(table: &ParamTable, cmd: &str, name: &str, value: Value) -> ArgValue {
    ArgValue::new(slot(table, cmd, name), value)
}

pub(crate) fn call(frame: u64, name: &str, args: Vec<ArgValue>) -> VmEvent {
    VmEvent::DomainCall {
        frame,
        domain: Domain::Graphics,
        name: name.into(),
        args,
        script: None,
        pc: None,
    }
}

pub(crate) fn test_gpu_context() -> Option<yu_render::wgpu::GpuContext> {
    static CONTEXT: std::sync::OnceLock<Option<yu_render::wgpu::GpuContext>> = std::sync::OnceLock::new();
    let ctx = CONTEXT
        .get_or_init(|| yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default()).ok())
        .clone();
    if ctx.is_none() && std::env::var_os("YU_REQUIRE_GPU").is_some_and(|v| v == "1") {
        panic!("YU_REQUIRE_GPU=1 but no wgpu adapter is available for tests");
    }
    ctx
}

pub(crate) fn gpu_adapter_available() -> bool {
    test_gpu_context().is_some()
}
