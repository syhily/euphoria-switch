use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::Severity;
use yu_model::code;
use yu_model::diag;
use yu_model::value::ElemType;

use crate::vm::CmdWindow;
use crate::vm::ExecState;
use crate::vm::Vm;

pub(crate) fn apply_script_statics(vm: &mut Vm, script_id: u32) -> Result<(), Diag> {
    if vm.semantics().script_decls != crate::semantics::ScriptDeclMode::LoadTime {
        return Ok(());
    }
    let Some(script) = vm.tables().script(script_id) else {
        return Ok(());
    };
    let mut decls: Vec<(u32, ElemType, Vec<CmdWindow>)> = Vec::new();

    let mut pending: Vec<Diag> = Vec::new();
    for pc in 0..script.group_count() {
        let Some(group) = script.group(pc) else {
            continue;
        };
        let name = vm.tables().boot.yscm.command(group.opcode).map(|c| c.name.as_str());
        let ty = match name {
            Some("S_INT" | "INT") => ElemType::Int,
            Some("S_FLT" | "FLT") => ElemType::Float,
            Some("S_STR" | "STR") => ElemType::Str,
            _ => continue,
        };
        let mut windows = Vec::new();
        for rec in script.group_windows(pc) {
            let Some(payload) = script.window_payload(rec) else {
                if rec.length != 0 {
                    pending.push(diag::recoverable(
                        code::rt::EXPR_MALFORMED,
                        Boundary::Script,
                        format!(
                            "startup declaration s{script_id} pc{pc} window kind={} declared length {} but payload unavailable",
                            rec.kind, rec.length
                        ),
                    ));
                }
                continue;
            };
            windows.push(CmdWindow {
                rec: *rec,
                payload: payload.to_vec(),
                instrs: None,
                const_value: None,
                lvalue_plan: None,
                simple: None,
                eval_fails: false,
                label_const: false,
                label: None,
                int_expr: None,
            });
        }
        if !windows.is_empty() {
            decls.push((pc as u32, ty, windows));
        }
    }
    for (pc, ty, windows) in decls {
        let st = ExecState::new(script_id, pc);
        let lv = match vm.eval_lvalue_window(&st, &windows[0]) {
            Ok(lv) => lv,
            Err(d) => {
                pending.push(declaration_failure(script_id, pc, d));
                continue;
            }
        };

        if vm.store().slot(lv.var).is_some() {
            continue;
        }
        let dims: Vec<usize> = lv.indices.iter().map(|&d| d.max(0) as usize).collect();
        let init = match windows.get(1) {
            Some(w) if !w.payload.is_empty() => match vm.eval_window(&st, w) {
                Ok(v) => v,
                Err(d) => {
                    pending.push(declaration_failure(script_id, pc, d));
                    ty.default_value()
                }
            },
            _ => ty.default_value(),
        };
        vm.store_mut().reset_declared(lv.var, ty, &dims, &init);
    }
    for d in pending {
        vm.report(d);
    }
    Ok(())
}

fn declaration_failure(script_id: u32, pc: u32, d: Diag) -> Diag {
    if matches!(d.severity, Severity::Fatal) {
        diag::recoverable(
            code::rt::EXPR_MALFORMED,
            Boundary::Script,
            format!(
                "startup declaration s{script_id} pc{pc} evaluation failed (original {}): {}",
                d.code, d.detail
            ),
        )
    } else {
        d
    }
}
