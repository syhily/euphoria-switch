use crate::container::{find_nul, read_header, truncated, u32_at};
use yu_diag::Diag;

pub const MESSAGE_COUNT: usize = 37;

pub const KEY_TABLE_BYTES: usize = 0x100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arg {
    pub name: Box<str>,

    pub flag: u8,

    pub kind: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: Box<str>,

    pub argc: u8,

    pub args: Vec<Arg>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandTable {
    pub version: u32,

    pub commands: Vec<Command>,

    pub messages: Vec<Vec<u8>>,

    pub key_table: Box<[u8; KEY_TABLE_BYTES]>,
}

impl CommandTable {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_header(buf, origin, b"YSCM")?;
        let count = header.word08 as usize;
        let mut at = 0x10usize;
        let mut commands = Vec::with_capacity(count.min(4096));
        for _index in 0..count {
            let name_end = find_nul(buf, at, origin, "YSCM command name")?;
            let name = &buf[at..name_end];
            let argc = *buf.get(name_end + 1).ok_or_else(|| {
                truncated(
                    origin,
                    name_end + 2,
                    buf.len(),
                    "YSCM command argument count",
                )
            })?;
            let mut at_arg = name_end + 2;
            let mut args = Vec::with_capacity(usize::from(argc));
            for _ in 0..argc {
                let end = find_nul(buf, at_arg, origin, "YSCM argument name")?;
                let flag = *buf.get(end + 1).ok_or_else(|| {
                    truncated(origin, end + 2, buf.len(), "YSCM argument metadata")
                })?;
                let kind = *buf.get(end + 2).ok_or_else(|| {
                    truncated(origin, end + 3, buf.len(), "YSCM argument metadata")
                })?;
                args.push(Arg {
                    name: String::from_utf8_lossy(&buf[at_arg..end])
                        .into_owned()
                        .into(),
                    flag,
                    kind,
                });
                at_arg = end + 3;
            }
            commands.push(Command {
                name: String::from_utf8_lossy(name).into_owned().into(),
                argc,
                args,
            });
            at = at_arg;
        }
        let mut messages = Vec::with_capacity(MESSAGE_COUNT);
        for _ in 0..MESSAGE_COUNT {
            let end = find_nul(buf, at, origin, "YSCM message")?;
            messages.push(buf[at..end].to_vec());
            at = end + 1;
        }
        if at + KEY_TABLE_BYTES > buf.len() {
            return Err(truncated(
                origin,
                at + KEY_TABLE_BYTES,
                buf.len(),
                "YSCM trailing table",
            ));
        }
        let mut key_table = Box::new([0u8; KEY_TABLE_BYTES]);
        key_table.copy_from_slice(&buf[at..at + KEY_TABLE_BYTES]);
        let _ = u32_at(buf, 0x0c);

        Ok(Self {
            version: header.version,
            commands,
            messages,
            key_table,
        })
    }

    #[must_use]
    pub fn name_of(&self, index: u16) -> Option<&str> {
        self.commands
            .get(usize::from(index))
            .map(|c| c.name.as_ref())
    }

    #[must_use]
    pub fn index_of(&self, name: &str) -> Option<u16> {
        self.commands
            .iter()
            .position(|c| c.name.as_ref() == name)
            .and_then(|i| u16::try_from(i).ok())
    }

    #[must_use]
    pub fn len(&self) -> u16 {
        u16::try_from(self.commands.len()).unwrap_or(u16::MAX)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}
