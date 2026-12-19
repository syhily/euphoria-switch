use crate::value::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VarSpace {
    At,

    Dollar,

    LegacyNum,

    LegacyStr,

    Other(u8),
}

impl VarSpace {
    pub const fn from_prefix(b: u8) -> Self {
        match b {
            0x40 => VarSpace::At,
            0x24 => VarSpace::Dollar,
            0x23 => VarSpace::LegacyStr,
            0x60 => VarSpace::LegacyNum,
            other => VarSpace::Other(other),
        }
    }

    pub const fn for_elem(ty: ElemType) -> Self {
        match ty {
            ElemType::Int | ElemType::Float => VarSpace::At,
            ElemType::Str => VarSpace::Dollar,
        }
    }

    pub const fn is_legacy(self) -> bool {
        matches!(self, VarSpace::LegacyNum | VarSpace::LegacyStr)
    }

    pub const fn prefix(self) -> u8 {
        match self {
            VarSpace::At => 0x40,
            VarSpace::Dollar => 0x24,
            VarSpace::LegacyStr => 0x23,
            VarSpace::LegacyNum => 0x60,
            VarSpace::Other(b) => b,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VarRef {
    pub space: VarSpace,
    pub id: u16,
}

impl VarRef {
    pub const fn new(space: VarSpace, id: u16) -> Self {
        Self { space, id }
    }

    pub fn display(&self) -> String {
        format!("{}{}", self.space.prefix() as char, self.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElemType {
    Int,
    Float,
    Str,
}

impl ElemType {
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(ElemType::Int),
            2 => Some(ElemType::Float),
            3 => Some(ElemType::Str),
            _ => None,
        }
    }

    pub const fn default_value(self) -> Value {
        match self {
            ElemType::Int => Value::Int(0),
            ElemType::Float => Value::Float(0.0),
            ElemType::Str => Value::Str(Vec::new()),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            ElemType::Int => "INT",
            ElemType::Float => "FLT",
            ElemType::Str => "STR",
        }
    }
}
