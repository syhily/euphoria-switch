use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::truncated;
use crate::container::u32_at;
use crate::key::xor_segment;
use crate::script::yscm::CommandTable;
use crate::script::ystb::Layout;
use crate::script::ystb::V2Raw;
use crate::script::ystb::checked_at;
use crate::script::ystb::control_ops;
use crate::script::ystb::encrypt_v2;
use crate::script::ystb::is_v2;
use crate::script::ystb::key_suspect;
use crate::script::ystb::limit;
use crate::script::ystb::returncode_op;
use crate::script::ystb::v2_header;
use crate::script::ystb::walk_v2::walk_v2;
use crate::script::ystb::ystb_version;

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
                     RETURNCODE needs the command table; use `Segments::decrypt_with_table`\
                     (see divergences/DIV-007)"
                )));
        }
        Self::decrypt_v5(data, key, origin)
    }

    pub fn decrypt_with_table(data: &[u8], key: &[u8; 4], table: &CommandTable, origin: &[u8]) -> Result<Self, Diag> {
        let version = ystb_version(data, origin)?;
        if is_v2(version) {
            Self::decrypt_v2(data, key, table, origin)
        } else {
            Self::decrypt_v5(data, key, origin)
        }
    }

    pub(super) fn decrypt_v5(data: &[u8], key: &[u8; 4], origin: &[u8]) -> Result<Self, Diag> {
        let version = ystb_version(data, origin)?;
        let count = u32_at(data, 8);
        let s1 = u32_at(data, 0x0c) as usize;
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
            tail_word: u32_at(data, 0x1c),
            trailing: data[end..].to_vec(),
            code_offsets: Vec::new(),
        };
        segs.self_check(origin)?;
        Ok(segs)
    }

    pub(super) fn decrypt_v2(data: &[u8], key: &[u8; 4], table: &CommandTable, origin: &[u8]) -> Result<Self, Diag> {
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
        let mut args_index = Vec::with_capacity(walk.iter().map(|i| usize::from(i.argc)).sum::<usize>() * 12);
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
                        let target_pc = walk.binary_search_by_key(&target, |i| i.head).map_err(|_| {
                            Diag::fatal(code::YBN_LAYOUT, Boundary::Format)
                                .at_data(origin, at as u64)
                                .with_detail(format!(
                                    "V2 control-flow target {target:#x} is not an instruction start\
                                         (instruction {pc} window {slot})"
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

    pub(super) fn self_check(&self, origin: &[u8]) -> Result<(), Diag> {
        let count = usize::try_from(self.count).map_err(|_| limit(origin, 8, "count"))?;
        let inst_bytes = count.checked_mul(4).ok_or_else(|| limit(origin, 8, "count × 4"))?;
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
            let ty = u16::from(self.args_index[at + 2]) | u16::from(self.args_index[at + 3]) << 8;
            let size = u32::from_le_bytes(self.args_index[at + 4..at + 8].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(self.args_index[at + 8..at + 12].try_into().unwrap()) as usize;
            if ty != 0 && size > 0 {
                let fits = offset.checked_add(size).is_some_and(|v| v <= self.args_data.len());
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
        let size = [
            0x20usize,
            self.inst.len(),
            self.args_index.len(),
            self.args_data.len(),
            self.line_numbers.len(),
            self.trailing.len(),
        ]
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
        for seg in [&self.inst, &self.args_index, &self.args_data, &self.line_numbers] {
            let mut copy = seg.clone();
            xor_segment(&mut copy, key);
            out.extend_from_slice(&copy);
        }
        out.extend_from_slice(&self.trailing);
        out
    }
}
