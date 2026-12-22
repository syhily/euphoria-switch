use crate::event::ArgValue;
use crate::event::Domain;
use crate::event::DomainArg;

#[derive(Clone, Debug, PartialEq)]
pub enum VmEvent {
    FrameStart {
        frame: u64,
    },

    FrameEnd {
        frame: u64,
    },

    Text {
        frame: u64,
        id: Vec<u8>,
        bytes: Vec<u8>,
    },

    DomainCall {
        frame: u64,
        domain: Domain,
        name: String,
        args: Vec<ArgValue>,
        script: Option<u32>,
        pc: Option<u32>,
    },
}

impl VmEvent {
    pub fn domain_args<'a>(&'a self, yscm: &'a crate::tables::YscmTable) -> Option<Vec<DomainArg<'a>>> {
        let Self::DomainCall { name, args, .. } = self else {
            return None;
        };
        let opcode = yscm.index_of(name);
        Some(
            args.iter()
                .map(|a| {
                    let pname = opcode.and_then(|i| yscm.param(i as u8, a.slot)).map_or_else(
                        || std::borrow::Cow::Owned(format!("@{}", a.slot)),
                        |p| std::borrow::Cow::Borrowed(p.name.as_str()),
                    );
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
            Self::FrameStart { .. } | Self::FrameEnd { .. } => "frame",
            Self::Text { .. } => "text",
            Self::DomainCall { domain, .. } => domain.as_str(),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::FrameStart { .. } => "frame_start",
            Self::FrameEnd { .. } => "frame_end",
            Self::Text { .. } => "text",
            Self::DomainCall { .. } => "domain_call",
        }
    }

    pub fn frame(&self) -> u64 {
        match self {
            Self::FrameStart { frame }
            | Self::FrameEnd { frame }
            | Self::Text { frame, .. }
            | Self::DomainCall { frame, .. } => *frame,
        }
    }
}
