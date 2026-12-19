use crate::event::ArgValue;
use crate::event::Domain;
use crate::event::DomainArg;
use crate::event::JumpKind;

#[derive(Clone, Debug, PartialEq)]
pub enum VmEvent {
    FrameStart {
        frame: u64,
    },

    FrameEnd {
        frame: u64,
    },

    Command {
        frame: u64,
        script: u32,
        pc: u32,

        name: String,

        args: Vec<ArgValue>,
    },

    CommandState {
        frame: u64,
        script: u32,
        pc: u32,
        name: String,
        task: String,
        wait_frames: u32,
        deadline_ms: Option<u32>,
        priority: i64,
        enabled: bool,
        active: bool,
        finished: bool,
        task_order: Vec<String>,
        if_depth: usize,
        loop_depth: usize,
        gosub_depth: usize,
        now_ms: u32,
        store_slots: usize,
        store_generation: u64,
        store_fingerprint: String,
    },

    Jump {
        frame: u64,
        script: u32,
        pc: u32,
        to_pc: u32,
        to_script: u32,
        kind: JumpKind,
    },

    TaskSpawn {
        frame: u64,
        id: String,
        script: u32,
        pc: u32,
        enabled: bool,

        main: bool,
    },

    TaskFinish {
        frame: u64,
        id: String,
    },

    Wait {
        frame: u64,
        task: String,
        frames: Option<u32>,
        time_ms: Option<u32>,
    },

    Text {
        frame: u64,

        id: Vec<u8>,

        bytes: Vec<u8>,
    },

    ReturnCode {
        frame: u64,
        line: u32,
    },

    Fps {
        frame: u64,
        fps: u32,
        skip: bool,
    },

    SystemCall {
        frame: u64,
        name: String,
        args: Vec<ArgValue>,
    },

    DomainCall {
        frame: u64,
        domain: Domain,
        name: String,
        args: Vec<ArgValue>,
        script: Option<u32>,
        pc: Option<u32>,
    },

    End {
        frame: u64,
        restart: bool,
    },

    Diag {
        frame: u64,
        code: String,
        detail: String,
    },
}

impl VmEvent {
    pub fn domain_args<'a>(&'a self, yscm: &'a crate::tables::YscmTable) -> Option<Vec<DomainArg<'a>>> {
        let VmEvent::DomainCall { name, args, .. } = self else {
            return None;
        };
        let opcode = yscm.index_of(name);
        Some(
            args.iter()
                .map(|a| {
                    let pname = opcode
                        .and_then(|i| yscm.param(i as u8, a.slot))
                        .map(|p| std::borrow::Cow::Borrowed(p.name.as_str()))
                        .unwrap_or_else(|| std::borrow::Cow::Owned(format!("@{}", a.slot)));
                    DomainArg {
                        name: pname,
                        slot: a.slot,
                        value: &a.value,
                    }
                })
                .collect(),
        )
    }

    pub fn sub(&self) -> &'static str {
        match self {
            VmEvent::FrameStart { .. } | VmEvent::FrameEnd { .. } => "frame",
            VmEvent::Command { .. } | VmEvent::CommandState { .. } | VmEvent::Jump { .. } => "vm",
            VmEvent::TaskSpawn { .. } | VmEvent::TaskFinish { .. } | VmEvent::Wait { .. } => "task",
            VmEvent::Text { .. } | VmEvent::ReturnCode { .. } => "text",
            VmEvent::Fps { .. } => "system",
            VmEvent::SystemCall { .. } => "system",
            VmEvent::DomainCall { domain, .. } => domain.as_str(),
            VmEvent::End { .. } => "system",
            VmEvent::Diag { .. } => "diag",
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            VmEvent::FrameStart { .. } => "frame_start",
            VmEvent::FrameEnd { .. } => "frame_end",
            VmEvent::Command { .. } => "command",
            VmEvent::CommandState { .. } => "command_state",
            VmEvent::Jump { .. } => "jump",
            VmEvent::TaskSpawn { .. } => "task_spawn",
            VmEvent::TaskFinish { .. } => "task_finish",
            VmEvent::Wait { .. } => "wait",
            VmEvent::Text { .. } => "text",
            VmEvent::ReturnCode { .. } => "return_code",
            VmEvent::Fps { .. } => "fps",
            VmEvent::SystemCall { .. } => "system_call",
            VmEvent::DomainCall { .. } => "domain_call",
            VmEvent::End { .. } => "end",
            VmEvent::Diag { .. } => "diag",
        }
    }

    pub fn frame(&self) -> u64 {
        match self {
            VmEvent::FrameStart { frame }
            | VmEvent::FrameEnd { frame }
            | VmEvent::Command { frame, .. }
            | VmEvent::CommandState { frame, .. }
            | VmEvent::Jump { frame, .. }
            | VmEvent::TaskSpawn { frame, .. }
            | VmEvent::TaskFinish { frame, .. }
            | VmEvent::Wait { frame, .. }
            | VmEvent::Text { frame, .. }
            | VmEvent::ReturnCode { frame, .. }
            | VmEvent::Fps { frame, .. }
            | VmEvent::SystemCall { frame, .. }
            | VmEvent::DomainCall { frame, .. }
            | VmEvent::End { frame, .. }
            | VmEvent::Diag { frame, .. } => *frame,
        }
    }
}
