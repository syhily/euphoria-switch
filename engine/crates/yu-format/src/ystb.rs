use std::borrow::Cow;

use yu_log::{Boundary, Diag};

use crate::code;
use crate::container::{truncated, u32_at};
use crate::key::xor_segment;
use crate::yscm::CommandTable;

use crate::{Codec, DecodedScript, Group, LabelRef, LabelTable, Window};

const V2_MIN: u32 = 200;
const V2_MAX: u32 = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V2Raw {
   
    pub code: Vec<u8>,
   
    pub expr: Vec<u8>,
   
    pub padding: [u32; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Layout {
   
    V5,
   
    V2(V2Raw),
}

impl Layout {
   
    #[must_use]
    pub fn is_v2(&self) -> bool {
        matches!(self, Layout::V2(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segments {
   
    pub version: u32,
   
    pub layout: Layout,
   
    pub count: u32,
   
    pub inst: Vec<u8>,
   
    pub args_index: Vec<u8>,
   
    pub args_data: Vec<u8>,
   
    pub line_numbers: Vec<u8>,
   
    pub tail_word: u32,
   
    pub trailing: Vec<u8>,
   
    pub code_offsets: Vec<u32>,
}

impl Segments {
   
   
   
   
   
   
   
   
    pub fn decrypt(data: &[u8], key: &[u8; 4], origin: &[u8]) -> Result<Self, Diag> {
        let version = ystb_version(data, origin)?;
        if is_v2(version) {
            return Err(Diag::unimplemented(code::YBN_UNSUPPORTED, Boundary::Format)
                .at_data(origin, 4)
                .with_detail(format!(
                    "YSTB V2 (version {version}) layout differs from V5; detected via ysc command names \
                     RETURNCODE 需要命令表,请用 `Segments::decrypt_with_table`\
                     (见 divergences/DIV-007)"
                )));
        }
        Self::decrypt_v5(data, key, origin)
    }

   
   
   
    pub fn decrypt_with_table(
        data: &[u8],
        key: &[u8; 4],
        table: &CommandTable,
        origin: &[u8],
    ) -> Result<Self, Diag> {
        let version = ystb_version(data, origin)?;
        if is_v2(version) {
            Self::decrypt_v2(data, key, table, origin)
        } else {
            Self::decrypt_v5(data, key, origin)
        }
    }

    fn decrypt_v5(data: &[u8], key: &[u8; 4], origin: &[u8]) -> Result<Self, Diag> {
        let version = ystb_version(data, origin)?;
        let count = u32_at(data, 8);
        let s1 = u32_at(data, 0x0C) as usize;
        let s2 = u32_at(data, 0x10) as usize;
        let s3 = u32_at(data, 0x14) as usize;
        let s4 = u32_at(data, 0x18) as usize;
        let a1 = checked_at(0x20, s1, origin)?;
        let a2 = checked_at(a1, s2, origin)?;
        let a3 = checked_at(a2, s3, origin)?;
        let end = checked_at(a3, s4, origin)?;
        if end > data.len() {
            return Err(truncated(origin, end, data.len(), "YSTB four regions"));
        }
        let mut inst = data[0x20..a1].to_vec();
        let mut args_index = data[a1..a2].to_vec();
        let mut args_data = data[a2..a3].to_vec();
        let mut line_numbers = data[a3..end].to_vec();
        xor_segment(&mut inst, key);
        xor_segment(&mut args_index, key);
        xor_segment(&mut args_data, key);
        xor_segment(&mut line_numbers, key);
        let segs = Self {
            version,
            layout: Layout::V5,
            count,
            inst,
            args_index,
            args_data,
            line_numbers,
            tail_word: u32_at(data, 0x1C),
            trailing: data[end..].to_vec(),
            code_offsets: Vec::new(),
        };
        segs.self_check(origin)?;
        Ok(segs)
    }

   
   
   
   
   
    fn decrypt_v2(
        data: &[u8],
        key: &[u8; 4],
        table: &CommandTable,
        origin: &[u8],
    ) -> Result<Self, Diag> {
        let version = ystb_version(data, origin)?;
        let (code_size, expr_size, expr_offset, padding) = v2_header(data, origin)?;
        let code_end = checked_at(0x20, code_size, origin)?;
        let expr_end = checked_at(expr_offset, expr_size, origin)?;
        if expr_end > data.len() {
            return Err(truncated(origin, expr_end, data.len(), "YSTB V2 expr region"));
        }
        let mut code = data[0x20..code_end].to_vec();
        let mut expr = data[expr_offset..expr_end].to_vec();
        xor_segment(&mut code, key);
        xor_segment(&mut expr, key);
        let walk = walk_v2(&code, version, table, expr_size, origin)?;
        let mut inst = Vec::with_capacity(walk.len() * 4);
        let mut args_index =
            Vec::with_capacity(walk.iter().map(|i| usize::from(i.argc)).sum::<usize>() * 12);
        let mut line_numbers = Vec::with_capacity(walk.len() * 4);
        let control = control_ops(table);
        let rc_op = returncode_op(table, origin)?;
        for (pc, item) in walk.iter().enumerate() {
            inst.extend_from_slice(&[item.op, item.argc, 0, 0]);
            line_numbers.extend_from_slice(&item.line.to_le_bytes());
            if item.op == rc_op {
                for slot in 0..usize::from(item.argc) {
                    let mut w = [0u8; 12];
                    if slot == 0 {
                       
                       
                        let mut line = [0u8; 4];
                        line.copy_from_slice(&code[item.args_at..item.args_at + 4]);
                        w[0..2].copy_from_slice(&line[0..2]);
                        w[2..4].copy_from_slice(&line[2..4]);
                        if item.args_len >= 8 {
                           
                            w[4..8].copy_from_slice(&code[item.args_at + 4..item.args_at + 8]);
                        }
                    }
                    args_index.extend_from_slice(&w);
                }
                continue;
            }
            for slot in 0..usize::from(item.argc) {
                let at = item.args_at + slot * 12;
                let mut w = [0u8; 12];
                w.copy_from_slice(&code[at..at + 12]);
                if control.contains(&item.op) && slot > 0 {
                    let target = u32::from_le_bytes([w[4], w[5], w[6], w[7]]);
                    if target != 0 {
                        let target_pc = walk
                            .binary_search_by_key(&target, |i| i.head)
                            .map_err(|_| {
                                Diag::fatal(code::YBN_LAYOUT, Boundary::Format)
                                    .at_data(origin, at as u64)
                                    .with_detail(format!(
                                        "V2 control-flow target {target:#x} is not an instruction start\
                                         (指令 {pc} 的窗口 {slot})"
                                    ))
                            })?;
                       
                       
                        w[2..4].copy_from_slice(&[0, 0]);
                        w[4..8].copy_from_slice(&(target_pc as u32).to_le_bytes());
                    }
                }
                args_index.extend_from_slice(&w);
            }
        }
        let code_offsets = walk.iter().map(|i| i.head).collect();
        let segs = Self {
            version,
            layout: Layout::V2(V2Raw {
                code,
                expr: expr.clone(),
                padding,
            }),
            count: u32::try_from(walk.len()).unwrap_or(u32::MAX),
            inst,
            args_index,
            args_data: expr,
            line_numbers,
            tail_word: 0,
            trailing: data[expr_end..].to_vec(),
            code_offsets,
        };
        segs.self_check(origin)?;
        Ok(segs)
    }

   
   
   
   
    fn self_check(&self, origin: &[u8]) -> Result<(), Diag> {
        let count = usize::try_from(self.count).map_err(|_| limit(origin, 8, "count"))?;
        let inst_bytes = count
            .checked_mul(4)
            .ok_or_else(|| limit(origin, 8, "count × 4"))?;
        if inst_bytes > self.inst.len() {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, 8)
                .with_detail(format!(
                    "header count={count} needs {inst_bytes} bytes of instructions, got {} bytes",
                    self.inst.len()
                )));
        }
        let mut windows = 0usize;
        for index in 0..count {
            let argc = usize::from(self.inst[index * 4 + 1]);
            windows = windows
                .checked_add(argc)
                .ok_or_else(|| limit(origin, (index * 4 + 1) as u64, "argc sum"))?;
        }
        let expected = windows
            .checked_mul(12)
            .ok_or_else(|| limit(origin, 0x10, "window bytes"))?;
        if expected != self.args_index.len() {
            return Err(key_suspect(
                origin,
                format!(
                    "Σ argc × 12 = {expected} disagrees with the argument index region of {} bytes",
                    self.args_index.len()
                ),
            ));
        }
        for slot in 0..windows {
            let at = slot * 12;
            let ty = u16::from(self.args_index[at + 2])
                | u16::from(self.args_index[at + 3]) << 8;
            let size = u32::from_le_bytes(
                self.args_index[at + 4..at + 8].try_into().unwrap(),
            ) as usize;
            let offset = u32::from_le_bytes(
                self.args_index[at + 8..at + 12].try_into().unwrap(),
            ) as usize;
            if ty != 0 && size > 0 {
                let fits = offset
                    .checked_add(size)
                    .is_some_and(|v| v <= self.args_data.len());
                if !fits {
                    return Err(key_suspect(
                        origin,
                        format!(
                            "window {slot} offset {offset} + size {size} exceeds the argument data region of {} bytes",
                            self.args_data.len()
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

   
   
   
   
   
   
    #[must_use]
    pub fn encrypt(&self, version: u32, key: &[u8; 4]) -> Vec<u8> {
        if let Layout::V2(raw) = &self.layout {
            return encrypt_v2(self, raw, key);
        }
        let size = [0x20usize, self.inst.len(), self.args_index.len(), self.args_data.len(), self.line_numbers.len(), self.trailing.len()]
            .into_iter()
            .fold(0usize, usize::saturating_add);
        let mut out = Vec::with_capacity(size);
        out.extend_from_slice(b"YSTB");
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&self.count.to_le_bytes());
        out.extend_from_slice(&(self.inst.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.args_index.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.args_data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.line_numbers.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.tail_word.to_le_bytes());
        for seg in [
            &self.inst,
            &self.args_index,
            &self.args_data,
            &self.line_numbers,
        ] {
            let mut copy = seg.clone();
            xor_segment(&mut copy, key);
            out.extend_from_slice(&copy);
        }
        out.extend_from_slice(&self.trailing);
        out
    }
}

fn encrypt_v2(segs: &Segments, raw: &V2Raw, key: &[u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(0x20 + raw.code.len() + raw.expr.len() + segs.trailing.len());
    out.extend_from_slice(b"YSTB");
    out.extend_from_slice(&segs.version.to_le_bytes());
    out.extend_from_slice(&(raw.code.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw.expr.len() as u32).to_le_bytes());
    out.extend_from_slice(&((0x20 + raw.code.len()) as u32).to_le_bytes());
    for word in raw.padding {
        out.extend_from_slice(&word.to_le_bytes());
    }
    for seg in [&raw.code, &raw.expr] {
        let mut copy = seg.clone();
        xor_segment(&mut copy, key);
        out.extend_from_slice(&copy);
    }
    out.extend_from_slice(&segs.trailing);
    out
}

fn ystb_version(data: &[u8], origin: &[u8]) -> Result<u32, Diag> {
    if data.len() < 0x20 || &data[0..4] != b"YSTB" {
        return Err(Diag::fatal(code::MAGIC, Boundary::Format)
            .at_data(origin, 0)
            .with_detail(format!(
                "magic mismatch: expected YSTB, got {:?}",
                String::from_utf8_lossy(data.get(0..4).unwrap_or(b""))
            )));
    }
    Ok(u32_at(data, 4))
}

#[must_use]
pub fn is_v2(version: u32) -> bool {
    V2_MIN < version && version < V2_MAX
}

fn v2_header(data: &[u8], origin: &[u8]) -> Result<(usize, usize, usize, [u32; 3]), Diag> {
    let code_size = u32_at(data, 8) as usize;
    let expr_size = u32_at(data, 0x0C) as usize;
    let expr_offset = u32_at(data, 0x10) as usize;
    let expected = checked_at(0x20, code_size, origin)?;
    if expected != expr_offset {
        return Err(Diag::fatal(code::YBN_LAYOUT, Boundary::Format)
            .at_data(origin, 0x10)
            .with_detail(format!(
                "V2 header does not close: expr_offset {expr_offset:#x} != 0x20 + code_size {expected:#x}"
            )));
    }
    Ok((
        code_size,
        expr_size,
        expr_offset,
        [u32_at(data, 0x14), u32_at(data, 0x18), u32_at(data, 0x1C)],
    ))
}

struct V2Inst {
   
    head: u32,
    op: u8,
    argc: u8,
    line: u32,
   
    args_at: usize,
   
    args_len: usize,
}

fn walk_v2(
    code: &[u8],
    version: u32,
    table: &CommandTable,
    expr_size: usize,
    origin: &[u8],
) -> Result<Vec<V2Inst>, Diag> {
    let rc = returncode_op(table, origin)?;
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < code.len() {
        let head = u32::try_from(at).unwrap_or(u32::MAX);
        if code.len() - at < 6 {
            return Err(Diag::fatal(code::TRUNCATED, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "V2 instruction header truncated: offset {at}, {} bytes left",
                    code.len() - at
                )));
        }
        let op = code[at];
        let argc = code[at + 1];
        let line = u32::from_le_bytes([code[at + 2], code[at + 3], code[at + 4], code[at + 5]]);
        if usize::from(op) >= table.commands.len() {
            return Err(Diag::fatal(code::YBN_OPCODE, Boundary::Format)
                .at_data(origin, head as u64)
                .with_detail(format!(
                    "V2 instruction ordinal {op} exceeds the ysc table ({} entries)",
                    table.commands.len()
                )));
        }
        at += 6;
        if op == rc {
            let width = if version == 290 { 8 } else { 4 };
            let end = checked_at(at, width, origin)?;
            if end > code.len() {
                return Err(Diag::fatal(code::TRUNCATED, Boundary::Format)
                    .at_data(origin, at as u64)
                    .with_detail(format!(
                        "V2 RETURNCODE payload truncated: offset {at} needs {width} bytes, {} left",
                        code.len() - at
                    )));
            }
            out.push(V2Inst {
                head,
                op,
                argc,
                line,
                args_at: at,
                args_len: width,
            });
            at = end;
            continue;
        }
        let need = usize::from(argc)
            .checked_mul(12)
            .ok_or_else(|| limit(origin, at as u64, "V2 argc × 12"))?;
        let end = checked_at(at, need, origin)?;
        if end > code.len() {
            return Err(Diag::fatal(code::TRUNCATED, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "V2 argument window truncated: instruction offset {head}, argc {argc}, {} bytes left",
                    code.len() - at
                )));
        }
        for slot in 0..usize::from(argc) {
            let w = at + slot * 12;
            let typ = code[w + 2];
            let size = u32::from_le_bytes([code[w + 4], code[w + 5], code[w + 6], code[w + 7]])
                as usize;
            let offset =
                u32::from_le_bytes([code[w + 8], code[w + 9], code[w + 10], code[w + 11]])
                    as usize;
            if typ != 0 && size > 0 {
                let fits = offset
                    .checked_add(size)
                    .is_some_and(|v| v <= expr_size);
                if !fits {
                    return Err(key_suspect(
                        origin,
                        format!(
                            "V2 window (instruction offset {head}, slot {slot}) offset {offset} + size {size} \
                             超出 expr 段 {expr_size} 字节"
                        ),
                    ));
                }
            }
        }
        out.push(V2Inst {
            head,
            op,
            argc,
            line,
            args_at: at,
            args_len: 0,
        });
        at = end;
    }
    Ok(out)
}

fn control_ops(table: &CommandTable) -> Vec<u8> {
    ["IF", "ELSE", "LOOP"]
        .iter()
        .filter_map(|name| table.index_of(name))
        .filter_map(|index| u8::try_from(index).ok())
        .collect()
}

fn returncode_op(table: &CommandTable, origin: &[u8]) -> Result<u8, Diag> {
    table
        .index_of("RETURNCODE")
        .and_then(|index| u8::try_from(index).ok())
        .ok_or_else(|| {
            Diag::fatal(code::YBN_OPCODE, Boundary::Format)
                .at_data(origin, 0)
                .with_detail("V2 decoding requires `RETURNCODE` in the ysc table (by name; no hardcoding)")
        })
}

pub fn v2_code_offsets(
    data: &[u8],
    key: &[u8; 4],
    table: &CommandTable,
    origin: &[u8],
) -> Result<Vec<u32>, Diag> {
    let version = ystb_version(data, origin)?;
    if !is_v2(version) {
        return Err(Diag::fatal(code::YBN_LAYOUT, Boundary::Format)
            .at_data(origin, 4)
            .with_detail(format!(
                "v2_code_offsets got non-V2 version {version} (V5 labels are already instruction indices)"
            )));
    }
    let (code_size, expr_size, expr_offset, _) = v2_header(data, origin)?;
    let code_end = checked_at(0x20, code_size, origin)?;
    let expr_end = checked_at(expr_offset, expr_size, origin)?;
    if expr_end > data.len() {
        return Err(truncated(origin, expr_end, data.len(), "YSTB V2 expr region"));
    }
    let mut code = data[0x20..code_end].to_vec();
    xor_segment(&mut code, key);
    Ok(walk_v2(&code, version, table, expr_size, origin)?
        .iter()
        .map(|i| i.head)
        .collect())
}

pub fn decode(
    segs: &Segments,
    script_id: u32,
    table: &CommandTable,
    codec: Codec,
    origin: &[u8],
) -> Result<DecodedScript, Diag> {
    let count = usize::try_from(segs.count).map_err(|_| limit(origin, 8, "count"))?;
    let inst_bytes = count
        .checked_mul(4)
        .ok_or_else(|| limit(origin, 8, "count × 4"))?;
    if inst_bytes > segs.inst.len() {
        return Err(Diag::fatal(code::COUNT, Boundary::Format)
            .at_data(origin, 8)
            .with_detail(format!(
                "header count={count} needs {inst_bytes} bytes of instructions, got {} bytes",
                segs.inst.len()
            )));
    }
    let mut groups = Vec::with_capacity(count.min(4096));
    let mut labels = LabelTable::default();
   
   
   
   
    let mut by_name: std::collections::HashMap<&str, u16> =
        std::collections::HashMap::with_capacity(table.commands.len());
    for (index, command) in table.commands.iter().enumerate() {
        if let Ok(index) = u16::try_from(index) {
            by_name.entry(command.name.as_ref()).or_insert(index);
        }
    }
    let mut arg_at = 0usize;
    for index in 0..count {
        let base = index * 4;
        let opcode = segs.inst[base];
        let argc = usize::from(segs.inst[base + 1]);
        let name = table.name_of(u16::from(opcode)).ok_or_else(|| {
            Diag::fatal(code::YBN_OPCODE, Boundary::Format)
                .at_data(origin, index as u64)
                .with_detail(format!(
                    "instruction {index} ordinal {opcode} exceeds the ysc table ({} entries)",
                    table.len()
                ))
        })?;
        let need = argc
            .checked_mul(12)
            .and_then(|n| arg_at.checked_add(n))
            .ok_or_else(|| limit(origin, arg_at as u64, "argument window sum"))?;
        if need > segs.args_index.len() {
            return Err(Diag::fatal(code::YBN_ARGS, Boundary::Format)
                .at_data(origin, arg_at as u64)
                .with_detail(format!(
                    "argument window of instruction {index} ({name}) is out of bounds: index region is {} bytes",
                    segs.args_index.len()
                )));
        }
        let mut windows = Vec::with_capacity(argc.min(4096));
        for _ in 0..argc {
            let mut bytes = [0u8; 12];
            bytes.copy_from_slice(&segs.args_index[arg_at..arg_at + 12]);
            windows.push(Window { bytes });
            arg_at += 12;
        }
        collect_label_refs(
            &by_name,
            table,
            name,
            &windows,
            u32::try_from(index).unwrap_or(u32::MAX),
            &segs.args_data,
            codec,
            origin,
            &mut labels,
        )?;
        groups.push(Group {
            command: Cow::Owned(name.to_string()),
            windows,
        });
    }
    if arg_at != segs.args_index.len() {
        return Err(Diag::fatal(code::YBN_ARGS, Boundary::Format)
            .at_data(origin, arg_at as u64)
            .with_detail(format!(
                "{} bytes left in the argument index region unconsumed by any instruction",
                segs.args_index.len() - arg_at
            )));
    }
    Ok(DecodedScript {
        script_id,
        groups,
        labels,
    })
}

#[allow(clippy::too_many_arguments)]
fn collect_label_refs(
    by_name: &std::collections::HashMap<&str, u16>,
    table: &CommandTable,
    name: &str,
    windows: &[Window],
    group_index: u32,
    args_data: &[u8],
    codec: Codec,
    origin: &[u8],
    labels: &mut LabelTable,
) -> Result<(), Diag> {
    let Some(index) = by_name.get(name).copied() else {
        return Ok(());
    };
    let Some(command) = table.commands.get(usize::from(index)) else {
        return Ok(());
    };
    for window in windows {
        let slot = usize::from(u16::from(window.bytes[0]) | u16::from(window.bytes[1]) << 8);
        let Some(arg) = command.args.get(slot) else {
            continue;
        };
        if arg.name.as_ref() != "#" {
            continue;
        }
        let size = window_u32(window, 4) as usize;
        let offset = window_u32(window, 8) as usize;
        let Some(end) = offset.checked_add(size) else {
            continue;
        };
        if size < 5 || end > args_data.len() || args_data[offset] != b'M' {
            continue;
        }
        let len = usize::from(u16::from(args_data[offset + 1]) | u16::from(args_data[offset + 2]) << 8);
        let start = offset + 3;
        let Some(end) = start.checked_add(len) else {
            continue;
        };
        if end > args_data.len()
            || len < 2
            || args_data[start] != b'"'
            || args_data[end - 1] != b'"'
        {
            continue;
        }
        let inner = &args_data[start + 1..end - 1];
        let label = codec.decode(inner, origin)?;
        labels.entries.push(LabelRef {
            name: label,
            group: group_index,
        });
    }
    Ok(())
}

fn window_u32(window: &Window, at: usize) -> u32 {
    u32::from(window.bytes[at])
        | u32::from(window.bytes[at + 1]) << 8
        | u32::from(window.bytes[at + 2]) << 16
        | u32::from(window.bytes[at + 3]) << 24
}

fn checked_at(base: usize, len: usize, origin: &[u8]) -> Result<usize, Diag> {
    base.checked_add(len)
        .ok_or_else(|| limit(origin, base as u64, "region boundary"))
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}

fn key_suspect(origin: &[u8], detail: String) -> Diag {
    Diag::fatal(code::YBN_KEY, Boundary::Format)
        .at_data(origin, 0)
        .with_detail(format!("{detail} (structural self-check failed; likely a key mismatch)"))
}
