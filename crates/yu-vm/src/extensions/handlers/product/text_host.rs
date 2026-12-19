use yu_diag::Boundary;

use crate::ElemType;
use crate::Value;
use crate::VarSpace;
use crate::Vm;
use crate::VmError;
use crate::code;
use crate::diag;
use crate::task::StepOutcome;
use crate::vm::ExecState;
impl Vm {
    pub(super) fn product_com_text_host(
        &mut self,
        st: &mut ExecState,
        com: i64,
        target: Option<crate::expr::LValue>,
        pints: [Option<i64>; 3],
    ) -> Result<StepOutcome, VmError> {
        match com {
            23 => {
                {
                    let mut count = self.last_text_lines() as i64;
                    if let (Some(target_slot), Some(source_slot)) = (pints[0], pints[1]) {
                        if let (Ok(target_slot), Ok(source_slot)) =
                            (u16::try_from(target_slot), u16::try_from(source_slot))
                        {
                            let src = self.store().find_by_id(source_slot, VarSpace::Dollar);
                            let dst = self.store().find_by_id(target_slot, VarSpace::At);
                            if let (Some(src), Some(dst)) = (src, dst) {
                                let src_shape = self.var_shape(src);
                                let dst_shape = self.var_shape(dst);
                                if let (Some((src_ty, src_dims)), Some((dst_ty, dst_dims))) = (src_shape, dst_shape) {
                                    if src_ty == ElemType::Str && dst_ty == ElemType::Int {
                                        let src_len = src_dims.first().copied().unwrap_or(0);
                                        let dst_len = dst_dims.first().copied().unwrap_or(0);
                                        let mut n = 0usize;
                                        for i in 0..src_len.min(dst_len) {
                                            let value = self.store().read(src, &[i as i64]);
                                            let Ok(Value::Str(bytes)) = value else {
                                                break;
                                            };
                                            if bytes.is_empty() {
                                                break;
                                            }
                                            if let Err(d) = self.store_mut().write(
                                                dst,
                                                &[i as i64],
                                                &Value::Int(bytes.len() as i64),
                                            ) {
                                                self.report(d);
                                                break;
                                            }
                                            n += 1;
                                        }
                                        count = n as i64;
                                        self.report(diag::verbose(
                                            code::rt::PRODUCT_TRACE,
                                            Boundary::Script,
                                            format!(
                                                "PRODUCT[COM=23] {} lines -> length array {} + LET",
                                                n,
                                                dst.display()
                                            ),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    if let Some(target) = target {
                        self.write_target(st, &target, &Value::Int(count))?;
                    }
                }
                Ok(StepOutcome::Continue)
            }
            34 => {
                {
                    let free = self.disk_free_bytes();
                    if let Some(target) = target {
                        let value = free.and_then(|n| i64::try_from(n).ok()).unwrap_or(0);
                        self.write_target(st, &target, &Value::Int(value))?;
                    }
                    match free {
                        Some(n) => self.report(diag::verbose(
                            code::rt::PRODUCT_TRACE,
                            Boundary::Script,
                            format!("PRODUCT[COM=34] save-disk free {n}B -> LET"),
                        )),
                        None => self.report_aligned_stub(
                            "PRODUCT.COM=34",
                            "PRODUCT[COM=34] GetDiskFreeSpaceExA: the host injected no free-disk value; writing 0",
                        ),
                    }
                }
                Ok(StepOutcome::Continue)
            }
            51 | 52 => {
                {
                    self.report_aligned_stub(
                        "PRODUCT",
                        "COM=51/52 log init / write debuglog.txt: this host has no such debug file; same-shape no-op",
                    );
                }
                Ok(StepOutcome::Continue)
            }
            80 | 81 => {
                {
                    self.report_aligned_stub(
                        "PRODUCT",
                        "COM=80/81 render-path flag DAT_0087215c: the host's render path is platform-decided; no-op",
                    );
                }
                Ok(StepOutcome::Continue)
            }
            100 | 110 => {
                {
                    self.report_aligned_stub(
                        "PRODUCT",
                        "COM=100/110 ShowWindow: window lifecycle belongs to the host; no-op",
                    );
                }
                Ok(StepOutcome::Continue)
            }
            120 => {
                {
                    self . report_unimplemented_variant ("PRODUCT" , "COM=120" , "PRODUCT[COM=120] ShellExecuteA (opening IE): the host does not run external programs (security policy)" ,) ;
                }
                Ok(StepOutcome::Continue)
            }
            26 | 33 | 36 | 37 | 38 | 10_201 | 10_205 | 21_000 | 21_031 | 0x2776..=0x2779 => {
                {
                    let detail = format!(
                        "PRODUCT[COM={com}] branch is evidenced but not implemented (file/dialog/registry tools;\
            see docs/formats/v555-commercial.md §7.3)"
                    );
                    self.report_unimplemented_variant("PRODUCT", &format!("COM={com}"), &detail);
                }
                Ok(StepOutcome::Continue)
            }
            90 | 1001 | 20_011..=20_014 => {
                {}
                Ok(StepOutcome::Continue)
            }
            _ => {
                {
                    let key = format!("PRODUCT.COM={com}");
                    let detail = format!(
                        "PRODUCT[COM={com}] is not among the evidenced branches; the official handler is unknown,\
            aligned to no-op (add a branch after REA/trace evidence if implementation is needed)"
                    );
                    self.report_aligned_stub(&key, &detail);
                }
                Ok(StepOutcome::Continue)
            }
        }
    }
}
