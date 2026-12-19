use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::value::Value;

use crate::Vm;
use crate::VmError;
use crate::task::StepOutcome;

impl Vm {
    pub(super) fn product_com_file_drop(
        &mut self,
        com: i64,
        pstr: Option<Vec<u8>>,
        pstr2: Option<Vec<u8>>,
    ) -> Result<StepOutcome, VmError> {
        match com {
            12 => {
                {
                    let (Some(from), Some(to)) = (pstr.as_deref(), pstr2.as_deref()) else {
                        self.report(diag::recoverable(
                            code::rt::CMD_SLOT,
                            Boundary::Script,
                            "PRODUCT[COM=12] needs PSTR (source) and PSTR2 (target)",
                        ));
                        return Ok(StepOutcome::Continue);
                    };
                    let mut from = from.to_vec();
                    let mut to = to.to_vec();
                    for b in &mut from {
                        if *b == b'/' {
                            *b = b'\\';
                        }
                    }
                    for b in &mut to {
                        if *b == b'/' {
                            *b = b'\\';
                        }
                    }
                    let yscm = &self.tables().boot.yscm;
                    let Some(fileact) = yscm.index_of("FILEACT") else {
                        self.report_unimplemented_variant(
                            "PRODUCT",
                            "COM=12/FILEACT",
                            "the project's ysc lacks FILEACT; PRODUCT[COM=12] cannot map the file copy",
                        );
                        return Ok(StepOutcome::Continue);
                    };
                    let Some(decl) = yscm.command(fileact as u8) else {
                        return Ok(StepOutcome::Continue);
                    };
                    let slot = |name: &str| {
                        decl.params
                            .iter()
                            .position(|p| p.name == name)
                            .and_then(|i| u8::try_from(i).ok())
                    };
                    let (Some(file_slot), Some(file2_slot), Some(copy_slot)) =
                        (slot("FILE"), slot("FILE2"), slot("COPY"))
                    else {
                        self.report_unimplemented_variant(
                            "PRODUCT",
                            "COM=12/FILEACT-slots",
                            "the FILEACT argument table lacks FILE/FILE2/COPY; PRODUCT[COM=12] cannot map it",
                        );
                        return Ok(StepOutcome::Continue);
                    };
                    self.emit_domain(
                        Domain::File,
                        "FILEACT",
                        vec![
                            ArgValue::new(file_slot, Value::Str(from)),
                            ArgValue::new(file2_slot, Value::Str(to)),
                            ArgValue::new(copy_slot, Value::Int(1)),
                        ],
                    );
                }
                Ok(StepOutcome::Continue)
            }
            21 | 24 => {
                {
                    let count = match pstr.as_deref() {
                        Some(prefix) => {
                            let files = self.list_asset_dir(prefix);
                            let n = files.len();
                            if let Some(state) = self.extensions.as_mut() {
                                state.drop_files = files;
                                state.drop_file_num = n as i32;
                            }
                            n
                        }
                        None => {
                            if let Some(state) = self.extensions.as_mut() {
                                state.drop_files.clear();
                                state.drop_file_num = 0;
                            }
                            0
                        }
                    };
                    let label = pstr
                        .as_deref()
                        .map(|p| format!("{:?}", String::from_utf8_lossy(p)))
                        .unwrap_or_else(|| "<missing PSTR>".to_string());
                    self.report(diag::verbose(
                        code::rt::PRODUCT_TRACE,
                        Boundary::Script,
                        format!("PRODUCT[COM={com}] PSTR={label}: enumerated {count} files"),
                    ));
                }
                Ok(StepOutcome::Continue)
            }
            _ => Ok(StepOutcome::Continue),
        }
    }
}
