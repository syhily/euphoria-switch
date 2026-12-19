use std::borrow::Cow;

use super::Boundary;
use super::Diag;
use super::DiagFields;
use super::Loc;
use super::Severity;
use crate::json::Json;
use crate::json::{self};

impl Diag {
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

    fn write_json(&self, out: &mut String) {
        out.push('{');
        self.write_json_fields(out);
        out.push('}');
    }

    fn write_json_fields(&self, out: &mut String) {
        out.push_str("\"code\":");
        json::write_string(out, self.code.as_ref());
        out.push_str(",\"severity\":");
        json::write_string(out, self.severity.as_str());
        out.push_str(",\"boundary\":");
        json::write_string(out, self.boundary.as_str());
        out.push_str(",\"where\":");
        self.write_loc(out);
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

    fn write_loc(&self, out: &mut String) {
        match &self.where_ {
            Loc::Script { file, label, pc, cmd } => {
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
    }

    pub fn from_json_line(line: &str) -> Result<Self, String> {
        let value = json::parse(line).map_err(|e| format!("{} at byte {}", e.message, e.offset))?;
        Self::from_json(&value)
    }

    fn from_json(value: &Json) -> Result<Self, String> {
        let obj = json::as_obj(value)?;
        let code = json::as_str(required(obj, "code")?)?.to_string();
        let severity_text = json::as_str(required(obj, "severity")?)?;
        let severity = Severity::parse(severity_text).ok_or_else(|| format!("unknown severity `{severity_text}`"))?;
        let boundary_text = json::as_str(required(obj, "boundary")?)?;
        let boundary = Boundary::parse(boundary_text).ok_or_else(|| format!("unknown boundary `{boundary_text}`"))?;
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

fn required<'a>(obj: &'a [(String, Json)], key: &str) -> Result<&'a Json, String> {
    json::get(obj, key).ok_or_else(|| format!("missing field `{key}`"))
}

fn parse_loc(value: &Json) -> Result<Loc, String> {
    let obj = json::as_obj(value)?;
    let kind = json::as_str(required(obj, "kind")?)?;
    match kind {
        "script" => {
            let file = json::as_str(required(obj, "file")?)?.to_string();
            let label = match required(obj, "label")? {
                Json::Null => None,
                other => Some(json::as_str(other)?.to_string()),
            };
            let pc = json::as_i64(required(obj, "pc")?)?;
            let pc = u32::try_from(pc).map_err(|_| format!("pc out of range: {pc}"))?;
            let cmd = match required(obj, "cmd")? {
                Json::Null => None,
                other => Some(json::as_str(other)?.to_string()),
            };
            Ok(Loc::script(file, label, pc, cmd))
        }
        "data" => {
            let path = json::bytes_from_string(json::as_str(required(obj, "path")?)?)?;
            let offset = json::as_i64(required(obj, "offset")?)?;
            let offset = u64::try_from(offset).map_err(|_| format!("offset out of range: {offset}"))?;
            Ok(Loc::data(path, offset))
        }
        "table" => Ok(Loc::table(json::as_str(required(obj, "name")?)?.to_string())),
        "none" => Ok(Loc::None),
        other => Err(format!("unknown location kind `{other}`")),
    }
}
