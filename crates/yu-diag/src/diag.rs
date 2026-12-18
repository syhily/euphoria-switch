use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag(pub(crate) Box<DiagFields>);

impl Diag {
    pub fn new(code: &'static str, severity: Severity, boundary: Boundary) -> Self {
        Self(Box::new(DiagFields {
            code: Cow::Borrowed(code),
            severity,
            boundary,
            where_: Loc::None,
            detail: String::new(),
            causes: Vec::new(),
        }))
    }

    pub fn from_fields(fields: DiagFields) -> Self {
        Self(Box::new(fields))
    }

    pub fn fatal(code: &'static str, boundary: Boundary) -> Self {
        Self::new(code, Severity::Fatal, boundary)
    }

    pub fn recoverable(code: &'static str, boundary: Boundary) -> Self {
        Self::new(code, Severity::Recoverable, boundary)
    }

    pub fn unimplemented(code: &'static str, boundary: Boundary) -> Self {
        Self::new(code, Severity::Unimplemented, boundary)
    }

    pub fn info(code: &'static str, boundary: Boundary) -> Self {
        Self::new(code, Severity::Info, boundary)
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn at(mut self, loc: Loc) -> Self {
        self.where_ = loc;
        self
    }

    pub fn at_data(self, path: impl Into<Vec<u8>>, offset: u64) -> Self {
        self.at(Loc::data(path, offset))
    }

    pub fn at_table(self, name: impl Into<String>) -> Self {
        self.at(Loc::table(name))
    }

    pub fn caused_by(mut self, cause: Diag) -> Self {
        self.causes.push(cause);
        self
    }

    pub fn is_missing(&self) -> bool {
        self.code == code::vfs::MISSING
    }

    pub fn to_json_line(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }

    pub fn to_json_line_with_sub(&self, sub: &str) -> String {
        let mut out = String::with_capacity(160);
        out.push_str("{\"sub\":");
        json::write_string(&mut out, sub);
        out.push(',');
        self.write_json_fields(&mut out);
        out.push('}');
        out
    }

    pub(super) fn write_json(&self, out: &mut String) {
        out.push('{');
        self.write_json_fields(out);
        out.push('}');
    }

    pub(super) fn write_json_fields(&self, out: &mut String) {
        out.push_str("\"code\":");
        json::write_string(out, self.code.as_ref());
        out.push_str(",\"severity\":");
        json::write_string(out, self.severity.as_str());
        out.push_str(",\"boundary\":");
        json::write_string(out, self.boundary.as_str());
        out.push_str(",\"where\":");
        match &self.where_ {
            Loc::Script {
                file,
                label,
                pc,
                cmd,
            } => {
                out.push_str("{\"kind\":\"script\",\"file\":");
                json::write_string(out, file);
                out.push_str(",\"label\":");
                match label {
                    Some(v) => json::write_string(out, v),
                    None => out.push_str("null"),
                }
                out.push_str(",\"pc\":");
                out.push_str(&pc.to_string());
                out.push_str(",\"cmd\":");
                match cmd {
                    Some(v) => json::write_string(out, v),
                    None => out.push_str("null"),
                }
                out.push('}');
            }
            Loc::Data { path, offset } => {
                out.push_str("{\"kind\":\"data\",\"path\":");
                json::write_bytes(out, path);
                out.push_str(",\"offset\":");
                out.push_str(&offset.to_string());
                out.push('}');
            }
            Loc::Table { name } => {
                out.push_str("{\"kind\":\"table\",\"name\":");
                json::write_string(out, name);
                out.push('}');
            }
            Loc::None => out.push_str("{\"kind\":\"none\"}"),
        }
        out.push_str(",\"detail\":");
        json::write_string(out, &self.detail);
        out.push_str(",\"causes\":[");
        for (i, cause) in self.causes.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            cause.write_json(out);
        }
        out.push(']');
    }

    pub fn from_json_line(line: &str) -> Result<Self, String> {
        let value = json::parse(line)?;
        Self::from_json(&value)
    }

    pub(super) fn from_json(value: &json::Json) -> Result<Self, String> {
        let obj = json::as_obj(value)?;
        let code = json::as_str(required(obj, "code")?)?.to_string();
        let severity_text = json::as_str(required(obj, "severity")?)?;
        let severity = Severity::parse(severity_text)
            .ok_or_else(|| format!("unknown severity `{severity_text}`"))?;
        let boundary_text = json::as_str(required(obj, "boundary")?)?;
        let boundary = Boundary::parse(boundary_text)
            .ok_or_else(|| format!("unknown boundary `{boundary_text}`"))?;
        let where_ = parse_loc(required(obj, "where")?)?;
        let detail = json::as_str(required(obj, "detail")?)?.to_string();
        let causes = json::as_arr(required(obj, "causes")?)?
            .iter()
            .map(Self::from_json)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self::from_fields(DiagFields {
            code: Cow::Owned(code),
            severity,
            boundary,
            where_,
            detail,
            causes,
        }))
    }
}
