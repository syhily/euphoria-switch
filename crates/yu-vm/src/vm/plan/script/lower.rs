use rustc_hash::FxHashMap;
use yu_model::event::Domain;
use yu_model::tables::ScriptFile;
use yu_model::tables::WindowRec;

use crate::vm::HandlerKind;
use crate::vm::Vm;
use crate::vm::plan::DirectExpr;
use crate::vm::plan::ExprRef;
use crate::vm::plan::Op;
use crate::vm::plan::Plan;
#[cfg(yu_aot)]
use crate::vm::plan::aot;
use crate::vm::plan::fuse_if_end_ops;
use crate::vm::plan::script::CompiledScript;
use crate::vm::plan::script::ScriptBuilder;
use crate::vm::plan::script::numbered_layers;
use crate::vm::plan::script::row_copy_plan;

impl Vm {
    pub(crate) fn lower_script(&self, script_id: u32) -> (Vec<Op>, ScriptBuilder) {
        let count = self.tables.script(script_id).map_or(0, ScriptFile::group_count);
        let mut builder = ScriptBuilder::new();
        let mut ops = Vec::with_capacity(count);
        if let Some(script) = self.tables.script(script_id) {
            for pc in 0..count {
                ops.push(self.compile_op_in(script, script_id, pc as u32, &mut builder));
            }
        }
        fuse_if_end_ops(&mut ops);
        (ops, builder)
    }

    pub(crate) fn compile_script(&mut self, script_id: u32) -> CompiledScript {
        #[cfg(yu_aot)]
        let (from_archive, (mut ops, builder)) = match aot::load(self, script_id) {
            Some(pair) => {
                self.aot_stats.loaded_scripts += 1;
                (true, pair)
            }
            None => {
                self.aot_stats.lowered_scripts += 1;
                (false, self.lower_script(script_id))
            }
        };
        #[cfg(not(yu_aot))]
        let (from_archive, (mut ops, builder)) = {
            self.aot_stats.lowered_scripts += 1;
            (false, self.lower_script(script_id))
        };
        let count = ops.len();
        let mut row_copies = Vec::new();
        let mut numbered = Vec::new();
        for pc in 0..ops.len() {
            if let Some(plan) = numbered_layers(&ops, &builder, pc) {
                ops[pc].plan = Plan::NumberedLayers(numbered.len() as u32);
                numbered.push(plan);
            } else if let Some(plan) = row_copy_plan(&ops, &builder.exprs, pc) {
                ops[pc].plan = Plan::RowCopy(row_copies.len() as u32);
                row_copies.push(plan);
            }
        }
        #[cfg(yu_aot)]
        let native = if from_archive {
            aot::install(script_id, &mut ops, &builder, &row_copies)
        } else {
            Box::default()
        };
        let mut direct = Vec::new();
        if self.extensions.is_none() {
            for op in &mut ops {
                let expr = match &mut op.plan {
                    Plan::LetScalar { value, .. } => value,
                    Plan::DeclareInt { init, .. } => init,
                    Plan::If { cond, .. } | Plan::ElseCond { cond, .. } => cond,
                    _ => continue,
                };
                if let ExprRef::Code { start, len } = *expr {
                    let start = start as usize;
                    if let Some(simple) = DirectExpr::lower(&builder.exprs[start..start + len as usize]) {
                        *expr = ExprRef::Direct(direct.len() as u32);
                        direct.push(simple);
                    }
                }
            }
        }
        CompiledScript {
            from_archive,
            windows: builder.windows,
            #[cfg(yu_aot)]
            native,
            direct: direct.into_boxed_slice(),
            row_copies: row_copies.into_boxed_slice(),
            numbered: numbered.into_boxed_slice(),
            ops: ops.into_boxed_slice(),
            exprs: builder.exprs.into_boxed_slice(),
            ints: builder.ints.into_boxed_slice(),
            strs: builder.strs.into_boxed_slice(),
            str_spans: builder.str_spans.into_boxed_slice(),
            str_parts: builder.str_parts.into_boxed_slice(),
            calls: builder.calls.into_boxed_slice(),
            call_args: builder.call_args.into_boxed_slice(),
            cg_args: builder.cg_args.into_boxed_slice(),
            cgacts: builder.cgacts.into_boxed_slice(),
            varinfos: builder.varinfos.into_boxed_slice(),
            loop_fills: builder.loop_fills.into_boxed_slice(),
            cmds: std::iter::repeat_with(|| None).take(count).collect(),
            failed: FxHashMap::default(),
        }
    }

    pub(crate) fn compile_op_in(
        &self,
        script: &ScriptFile,
        script_id: u32,
        pc: u32,
        builder: &mut ScriptBuilder,
    ) -> Op {
        let mut op = Op::GENERIC;
        let Some(group) = script.group(pc as usize) else {
            return op;
        };
        op.opcode = group.opcode;
        let Some(kind) = self.handler_of.get(usize::from(group.opcode)).copied() else {
            return op;
        };
        if self
            .translation
            .as_ref()
            .is_some_and(|table| table.has_literals(script_id, pc))
        {
            return op;
        }
        let windows = script.group_windows(pc as usize);
        let payload = |w: &WindowRec| -> Option<&[u8]> { script.window_payload(w) };
        op.plan = match kind {
            HandlerKind::Noop => Plan::Noop,
            HandlerKind::Ifend => Plan::IfEnd,
            HandlerKind::Ifblend => Plan::IfBlend,
            HandlerKind::Loopend => Plan::LoopEnd,
            HandlerKind::If if windows.len() >= 3 => self
                .compile_expr_payload(payload(&windows[0]), builder)
                .map(|cond| Plan::If {
                    cond,
                    else_pc: windows[1].length,
                    end_pc: windows[2].length,
                    fused_end_opcode: 0,
                })
                .unwrap_or(Plan::Generic),
            HandlerKind::Else => {
                if windows.is_empty() {
                    Plan::Noop
                } else if windows.len() >= 3 {
                    if windows[0].length == 0 {
                        Plan::ElseAlways
                    } else {
                        self.compile_expr_payload(payload(&windows[0]), builder)
                            .map(|cond| Plan::ElseCond {
                                cond,
                                next_pc: windows[1].length,
                            })
                            .unwrap_or(Plan::Generic)
                    }
                } else {
                    Plan::Generic
                }
            }
            HandlerKind::Loop if windows.len() >= 2 => {
                if windows[0].length == 0 {
                    Plan::LoopInf {
                        end_pc: windows[1].length,
                    }
                } else if let Some(limit) = self.compile_expr_payload(payload(&windows[0]), builder) {
                    let end_pc = windows[1].length;
                    self.compile_loop_fill(script, script_id, pc, end_pc, limit, builder)
                        .unwrap_or(Plan::Loop { limit, end_pc })
                } else {
                    Plan::Generic
                }
            }
            HandlerKind::Let if windows.len() == 2 => self
                .compile_let(
                    payload(&windows[0]),
                    (windows[0].slot >> 8) as u8,
                    payload(&windows[1]),
                    builder,
                )
                .unwrap_or(Plan::Generic),
            HandlerKind::Declare if !windows.is_empty() => self
                .compile_declare(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            HandlerKind::Domain(Domain::Graphics)
                if self
                    .tables
                    .boot
                    .yscm
                    .command(group.opcode)
                    .is_some_and(|d| matches!(d.name.as_str(), "CG" | "CGACT"))
                    && !windows.is_empty() =>
            {
                if self
                    .tables
                    .boot
                    .yscm
                    .command(group.opcode)
                    .is_some_and(|d| d.name == "CG")
                {
                    self.compile_cg(group.opcode, windows, script, builder)
                } else {
                    self.compile_cgact(group.opcode, windows, script, builder)
                }
                .unwrap_or(Plan::Generic)
            }
            HandlerKind::Go if !windows.is_empty() => (|| {
                let instrs = self.decode_window_strict(payload(&windows[0]))?;
                let name = self.decode_str_literal(&instrs)?;
                if name.is_empty() {
                    return None;
                }
                Some(Plan::Go(self.find_label_target(&name)?))
            })()
            .unwrap_or(Plan::Generic),
            HandlerKind::Gosub if !windows.is_empty() => {
                let call_translated = self
                    .translation
                    .as_ref()
                    .is_some_and(|table| table.has_call(script_id, pc));
                if call_translated {
                    Plan::Generic
                } else {
                    self.compile_gosub(group.opcode, windows, script, builder)
                        .unwrap_or(Plan::Generic)
                }
            }
            HandlerKind::Return => self
                .compile_return(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            HandlerKind::Varact => self
                .compile_shift(group.opcode, windows, script)
                .unwrap_or(Plan::Generic),
            HandlerKind::Varinfo => self
                .compile_varinfo(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            _ => Plan::Generic,
        };
        op
    }
}
