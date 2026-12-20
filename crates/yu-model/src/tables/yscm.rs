use std::collections::BTreeMap;

use yu_diag::Boundary;

use crate::code;
use crate::diag;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    Numeric,

    String,

    VariableRef,

    NumericOffset,

    Other(u8),
}

impl ParamKind {
    pub const fn from_code(b: u8) -> Self {
        match b {
            0 => ParamKind::Numeric,
            1 => ParamKind::String,
            2 => ParamKind::NumericOffset,
            4 | 5 | 6 | 8 => ParamKind::VariableRef,
            other => ParamKind::Other(other),
        }
    }

    pub const fn is_string(self) -> bool {
        matches!(self, ParamKind::String)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamDecl {
    pub name: String,

    pub kind: ParamKind,

    pub checker: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDecl {
    pub name: String,
    pub params: Vec<ParamDecl>,
}

#[derive(Clone, Debug)]
pub struct YscmTable {
    pub version: u32,
    pub commands: Vec<CommandDecl>,
    by_name: BTreeMap<String, usize>,

    pub format: yu_format::script::yscm::CommandTable,
}

impl YscmTable {
    pub fn from_format(fmt: yu_format::script::yscm::CommandTable) -> Result<Self, yu_diag::Diag> {
        let mut by_name = BTreeMap::new();
        let mut commands = Vec::with_capacity(fmt.commands.len());
        for (i, c) in fmt.commands.iter().enumerate() {
            if by_name.insert(c.name.to_string(), i).is_some() {
                return Err(diag::fatal(
                    code::table::INCOMPLETE,
                    Boundary::Table,
                    format!("ysc.ybn: duplicate command name `{}`", c.name),
                )
                .at_table("ysc.ybn"));
            }
            commands.push(CommandDecl {
                name: c.name.to_string(),
                params: c
                    .args
                    .iter()
                    .map(|a| ParamDecl {
                        name: a.name.to_string(),
                        kind: ParamKind::from_code(a.flag),
                        checker: a.kind,
                    })
                    .collect(),
            });
        }
        Ok(Self {
            version: fmt.version,
            commands,
            by_name,
            format: fmt,
        })
    }

    pub fn command(&self, index: u8) -> Option<&CommandDecl> {
        self.commands.get(index as usize)
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).copied()
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn param(&self, index: u8, slot: u8) -> Option<&ParamDecl> {
        self.command(index)?.params.get(slot as usize)
    }
}

pub const RANGE_MIN: [i64; 24] = [
    0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 128, 0, 1, 0, 1, 16, 128,
];

pub const RANGE_MAX: [i64; 24] = [
    0, 0, 0, 1, 2, 3, 3, 4, 8, 8, 15, 18, 256, 256, 512, 1024, 1024, 1024, 2048, 2048, 8192, 8192, 8192, 8192,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeViolation {
    pub error_code: u32,
}

pub fn keyword_range_check(kind: u8, value: i64, client_w: u32, client_h: u32) -> Result<(), RangeViolation> {
    let err = |error_code: u32| Err(RangeViolation { error_code });
    match kind {
        0 | 29..=255 => Ok(()),
        1 | 2 => {
            let lo = RANGE_MIN[usize::from(kind)];
            if value < lo { err(101_010) } else { Ok(()) }
        }
        3..=23 => {
            let lo = RANGE_MIN[usize::from(kind)] as u32;
            let hi = RANGE_MAX[usize::from(kind)] as u32;
            if (value as u32).wrapping_sub(lo) > hi.wrapping_sub(lo) {
                err(101_000)
            } else {
                Ok(())
            }
        }
        24 => {
            if (value as u32).wrapping_add(1) <= 0x100_0000 {
                Ok(())
            } else {
                err(101_020)
            }
        }
        25 => {
            if (value as u32) <= 0x00ff_ffff {
                Ok(())
            } else {
                err(101_030)
            }
        }
        26 => {
            if (value as u32) <= client_w.wrapping_sub(1) {
                Ok(())
            } else {
                err(101_000)
            }
        }
        27 => {
            if (value as u32) <= client_h.wrapping_sub(1) {
                Ok(())
            } else {
                err(101_000)
            }
        }
        28 => {
            if value < 0 {
                err(101_220)
            } else if value >= 4 {
                err(101_210)
            } else {
                Ok(())
            }
        }
    }
}
