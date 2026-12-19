use crate::value::ElemType;

#[derive(Clone, Debug, PartialEq)]
pub enum VarInit {
    Int(i64),
    Float(f64),
    Str(Vec<u8>),

    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VarRecord {
    pub kind: u8,

    pub group: u8,

    pub script_id: u16,

    pub var_id: u16,

    pub value_type: u8,
    pub dims: Vec<u32>,
    pub init: VarInit,
}

#[derive(Clone, Debug)]
pub struct VarImage {
    pub version: u32,
    pub records: Vec<VarRecord>,
}

impl VarImage {
    pub fn from_format(fmt: yu_format::script::ysvr::VarDecls) -> Result<Self, yu_diag::Diag> {
        use yu_format::script::ysvr::Init;

        let records = fmt
            .decls
            .iter()
            .map(|d| VarRecord {
                kind: d.kind,
                group: d.flag,
                script_id: d.file_id,
                var_id: d.slot,
                value_type: d.ty,
                dims: d.dims.clone(),
                init: match &d.init {
                    Init::None => VarInit::None,
                    Init::Int(v) => VarInit::Int(*v),
                    Init::Float(v) => VarInit::Float(*v),
                    Init::Str(s) => VarInit::Str(s.clone()),
                },
            })
            .collect();
        Ok(Self {
            version: fmt.version,
            records,
        })
    }

    pub fn globals(&self) -> impl Iterator<Item = &VarRecord> {
        self.records.iter().filter(|r| matches!(r.kind, 1 | 3))
    }

    pub fn locals_of(&self, script_id: u16) -> impl Iterator<Item = &VarRecord> {
        self.records
            .iter()
            .filter(move |r| r.kind == 2 && r.script_id == script_id)
    }
}

impl VarRecord {
    pub fn elem_type(&self) -> Option<ElemType> {
        ElemType::from_code(self.value_type)
    }

    pub fn init_value(&self) -> Option<crate::value::Value> {
        match &self.init {
            VarInit::Int(v) => Some(crate::value::Value::Int(*v)),
            VarInit::Float(v) => Some(crate::value::Value::Float(*v)),
            VarInit::Str(v) => Some(crate::value::Value::Str(decode_str_init(v))),
            VarInit::None => None,
        }
    }

    pub fn str_init_needs_eval(&self) -> bool {
        let VarInit::Str(raw) = &self.init else {
            return false;
        };
        if raw.is_empty() {
            return false;
        }
        match crate::expr::decode(raw) {
            Ok(ins) => !(ins.len() == 1 && ins[0].op == 0x4d),
            Err(_) => false,
        }
    }

    pub fn str_init_bytes(&self) -> Option<&[u8]> {
        match &self.init {
            VarInit::Str(raw) => Some(raw),
            _ => None,
        }
    }
}

pub fn decode_str_init(raw: &[u8]) -> Vec<u8> {
    let Ok(instrs) = crate::expr::decode(raw) else {
        return raw.to_vec();
    };
    let [ins] = instrs.as_slice() else {
        return raw.to_vec();
    };
    if ins.op != 0x4d {
        return raw.to_vec();
    }
    crate::expr::decode_string_literal(&ins.payload).unwrap_or_else(|_| raw.to_vec())
}
