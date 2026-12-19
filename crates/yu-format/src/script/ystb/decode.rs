use std::borrow::Cow;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::Codec;
use crate::code;
use crate::script::yscm::CommandTable;
use crate::script::ystb::DecodedScript;
use crate::script::ystb::Group;
use crate::script::ystb::LabelRefContext;
use crate::script::ystb::LabelTable;
use crate::script::ystb::Window;
use crate::script::ystb::collect_label_refs;
use crate::script::ystb::limit;
use crate::script::ystb::segments::Segments;

pub fn decode(
    segs: &Segments,
    script_id: u32,
    table: &CommandTable,
    codec: Codec,
    origin: &[u8],
) -> Result<DecodedScript, Diag> {
    let count = usize::try_from(segs.count).map_err(|_| limit(origin, 8, "count"))?;
    let inst_bytes = count.checked_mul(4).ok_or_else(|| limit(origin, 8, "count × 4"))?;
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
            LabelRefContext {
                group_index: u32::try_from(index).unwrap_or(u32::MAX),
                args_data: &segs.args_data,
                codec,
                origin,
                labels: &mut labels,
            },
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
