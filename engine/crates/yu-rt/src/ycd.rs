use yu_log::Boundary;

use crate::{code, diag};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SysVarDecl {
    pub name: String,

    pub value_type: u8,

    pub dims: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YcdParam {
    pub name: String,

    pub kind: u8,
    pub b1: u8,
    pub b2: u8,

    pub checker: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YcdCommand {
    pub name: String,
    pub params: Vec<YcdParam>,
}

#[derive(Clone, Debug)]
pub struct YcdTable {
    pub version: u32,
    pub header_count: u32,
    pub commands: Vec<YcdCommand>,

    pub system_variables: Vec<SysVarDecl>,

    pub settings: Vec<String>,

    pub keywords: Vec<String>,

    pub command_section_end: usize,

    pub placeholder_commands: usize,

    by_name: std::collections::BTreeMap<String, u16>,

    cmd_index: std::collections::BTreeMap<String, usize>,
}

impl YcdTable {
    pub fn parse(data: &[u8]) -> Result<Self, yu_log::Diag> {
        if data.len() < 0x10 {
            return Err(diag::fatal(
                code::table::INCOMPLETE,
                Boundary::Table,
                "YSCom.ycd is too short",
            )
            .at_table("YSCom.ycd"));
        }
        if &data[0..4] != b"YSCD" {
            return Err(diag::fatal(
                code::table::BAD_MAGIC,
                Boundary::Table,
                format!(
                    "YSCom.ycd bad magic {:?} != YSCD",
                    String::from_utf8_lossy(&data[0..4])
                ),
            )
            .at_table("YSCom.ycd"));
        }
        let version = le_u32(data, 4);
        let header_count = le_u32(data, 8);

        let mut off = 0x10usize;
        let mut commands = Vec::new();
        let mut placeholder_commands = 0usize;
        let mut cmd_index = std::collections::BTreeMap::new();
        for _ in 0..header_count {
            let Some((name, next)) = cstr(data, off) else {
                break;
            };
            off = next;
            if off >= data.len() {
                break;
            }
            let n = data[off] as usize;
            off += 1;
            let mut params = Vec::with_capacity(n);
            let mut ok = true;
            for _ in 0..n {
                let Some((pname, next)) = cstr(data, off) else {
                    ok = false;
                    break;
                };
                off = next;
                if off + 4 > data.len() {
                    ok = false;
                    break;
                }
                params.push(YcdParam {
                    name: pname,
                    kind: data[off],
                    b1: data[off + 1],
                    b2: data[off + 2],
                    checker: data[off + 3],
                });
                off += 4;
            }
            if !ok {
                break;
            }
            let is_placeholder = name == ");" || name.is_empty();
            if is_placeholder {
                placeholder_commands += 1;
            } else {
                cmd_index.insert(name.clone(), commands.len());
            }
            commands.push(YcdCommand { name, params });
        }
        let command_section_end = off;

        let (sys_off, count) = locate_system_section(data, command_section_end)?;
        let mut off = sys_off + 8;
        let mut system_variables = Vec::with_capacity(count);
        let mut by_name = std::collections::BTreeMap::new();
        for i in 0..count {
            let Some((name, next)) = cstr(data, off) else {
                return Err(diag::fatal(
                    code::table::INCOMPLETE,
                    Boundary::Table,
                    format!("YSCom.ycd system variable {i} has truncated name"),
                )
                .at_table("YSCom.ycd"));
            };
            off = next;
            if off + 2 > data.len() {
                return Err(diag::fatal(
                    code::table::INCOMPLETE,
                    Boundary::Table,
                    format!("YSCom.ycd system variable {i} has truncated type"),
                )
                .at_table("YSCom.ycd"));
            }
            let value_type = data[off];
            let dims_n = data[off + 1] as usize;
            off += 2;
            let mut dims = Vec::with_capacity(dims_n);
            for _ in 0..dims_n {
                if off + 4 > data.len() {
                    return Err(diag::fatal(
                        code::table::INCOMPLETE,
                        Boundary::Table,
                        format!("YSCom.ycd system variable {i} has truncated dimensions"),
                    )
                    .at_table("YSCom.ycd"));
                }
                dims.push(le_u32(data, off));
                off += 4;
            }
            by_name.insert(name.clone(), i as u16);
            system_variables.push(SysVarDecl {
                name,
                value_type,
                dims,
            });
        }
        if off != data.len() {
            if !(off + 8 <= data.len() && le_u32(data, off + 4) == 0) {
                return Err(diag::fatal(
                    code::table::INCOMPLETE,
                    Boundary::Table,
                    format!(
                        "YSCom.ycd system variable section end is not on a section boundary: reached {off}, file {} bytes",
                        data.len()
                    ),
                )
                .at_table("YSCom.ycd"));
            }
        }

        let settings = scan_settings(data, command_section_end, sys_off);
        let keywords = scan_keywords(data, command_section_end, sys_off);

        Ok(Self {
            version,
            header_count,
            commands,
            system_variables,
            settings,
            keywords,
            command_section_end,
            placeholder_commands,
            by_name,
            cmd_index,
        })
    }

    pub fn sys_var_id(&self, name: &str) -> Option<u16> {
        self.by_name.get(name).copied()
    }

    pub fn sys_var(&self, id: u16) -> Option<&SysVarDecl> {
        self.system_variables.get(id as usize)
    }

    pub fn command(&self, name: &str) -> Option<&YcdCommand> {
        self.cmd_index.get(name).map(|&i| &self.commands[i])
    }

    pub fn param(&self, command: &str, slot: usize) -> Option<&YcdParam> {
        self.command(command)?.params.get(slot)
    }
}

fn locate_system_section(data: &[u8], from: usize) -> Result<(usize, usize), yu_log::Diag> {
    let mut off = from;
    while off + 8 <= data.len() {
        let count = le_u32(data, off) as usize;
        if (1..=4096).contains(&count) && le_u32(data, off + 4) == 0 {
            if let Some(end) = walk_sys_vars(data, off + 8, count) {
                let first_is_sysvar = cstr(data, off + 8)
                    .map(|(n, _)| n.starts_with('_'))
                    .unwrap_or(false);

                let followed_by_section = end == data.len()
                    || (end + 8 <= data.len()
                        && le_u32(data, end + 4) == 0
                        && (1..=1_000_000).contains(&(le_u32(data, end) as usize)));
                if first_is_sysvar && followed_by_section {
                    return Ok((off, count));
                }
            }
        }
        off += 1;
    }
    Err(diag::fatal(
        code::table::INCOMPLETE,
        Boundary::Table,
        "YSCom.ycd system variable section not found (layout variant?)",
    )
    .at_table("YSCom.ycd"))
}

fn walk_sys_vars(data: &[u8], mut off: usize, count: usize) -> Option<usize> {
    for _ in 0..count {
        let (_, next) = cstr(data, off)?;
        off = next;
        if off + 2 > data.len() {
            return None;
        }
        let dims = data[off + 1] as usize;
        off += 2 + dims * 4;
        if off > data.len() {
            return None;
        }
    }
    Some(off)
}

fn scan_settings(data: &[u8], from: usize, to: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut off = from;
    while off < to {
        let Some((s, next)) = cstr(data, off) else {
            break;
        };
        off = next;
        if is_ident(&s) && s.chars().any(|c| c.is_ascii_uppercase()) {
            out.push(s);
        }
    }
    out
}

fn scan_keywords(data: &[u8], from: usize, to: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut off = from;
    while off < to {
        let Some((s, next)) = cstr(data, off) else {
            break;
        };
        off = next;
        if is_ident(&s) && seen.insert(s.clone()) {
            out.push(s);
        }
    }
    out
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$' || c == '#' || c == ';')
}

fn le_u32(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn cstr(data: &[u8], off: usize) -> Option<(String, usize)> {
    if off >= data.len() {
        return None;
    }
    let rest = &data[off..];
    let end = rest.iter().position(|&b| b == 0)?;

    let s = std::str::from_utf8(&rest[..end]).ok()?;
    if s.len() > 512 {
        return None;
    }
    Some((s.to_string(), off + end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_ycd() {
        let mut d = Vec::new();
        d.extend_from_slice(b"YSCD");
        d.extend_from_slice(&495u32.to_le_bytes());
        d.extend_from_slice(&3u32.to_le_bytes());
        d.extend_from_slice(&0u32.to_le_bytes());

        d.extend_from_slice(b"A\0");
        d.push(1);
        d.extend_from_slice(b"X\0");
        d.extend_from_slice(&[0, 0, 3, 0]);

        d.extend_from_slice(b"B\0");
        d.push(0);

        d.extend_from_slice(b");\0");
        d.push(0);

        d.extend_from_slice(&2u32.to_le_bytes());
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(b"_A\0");
        d.extend_from_slice(&[1, 0]);
        d.extend_from_slice(b"_B\0");
        d.extend_from_slice(&[3, 1]);
        d.extend_from_slice(&17u32.to_le_bytes());

        let t = YcdTable::parse(&d).unwrap();
        assert_eq!(t.version, 495);
        assert_eq!(t.commands.len(), 3);
        assert_eq!(t.placeholder_commands, 1);
        assert_eq!(t.system_variables.len(), 2);
        assert_eq!(t.sys_var_id("_A"), Some(0));
        assert_eq!(t.sys_var_id("_B"), Some(1));
        assert_eq!(t.param("A", 0).unwrap().kind, 0);
        assert_eq!(t.param("A", 0).unwrap().b2, 3);
    }

    #[test]
    fn rejects_bad_magic() {
        let d = b"NOPE\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        assert!(YcdTable::parse(d).is_err());
    }
}
