use super::*;

impl Vm {
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
    pub(crate) fn op_product(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut com: Option<i64> = None;
        let mut target: Option<LValue> = None;
       
        let mut pstr: Option<Vec<u8>> = None;
       
        let mut pstr2: Option<Vec<u8>> = None;
       
        let mut pints: [Option<i64>; 3] = [None; 3];
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");
            match name {
               
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                "COM" => match self.eval_window(st, w) {
                    Ok(v) => com = v.as_int(),
                    Err(d) => self.report(d),
                },
                "PSTR" if pstr.is_none() => match self.eval_window(st, w) {
                    Ok(Value::Str(bytes)) => pstr = Some(bytes),
                    Ok(other) => self.report(diag::recoverable(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!("PRODUCT[PSTR] needs a string; got {}", other.type_name()),
                    )),
                    Err(d) => self.report(d),
                },
                "PSTR2" if pstr2.is_none() => match self.eval_window(st, w) {
                    Ok(Value::Str(bytes)) => pstr2 = Some(bytes),
                    Ok(other) => self.report(diag::recoverable(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!("PRODUCT[PSTR2] needs a string; got {}", other.type_name()),
                    )),
                    Err(d) => self.report(d),
                },
                "PINT" | "PINT2" | "PINT3" => {
                    let index = match name {
                        "PINT" => 0,
                        "PINT2" => 1,
                        _ => 2,
                    };
                    match self.eval_window(st, w) {
                        Ok(v) => pints[index] = v.as_int(),
                        Err(d) => self.report(d),
                    }
                }
               
               
                _ => {
                    if let Err(d) = self.eval_window(st, w) {
                        self.report(d);
                    }
                }
            }
        }
        let Some(com) = com else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "PRODUCT missing COM",
            ));
            return Ok(StepOutcome::Continue);
        };
       
       
       
       
        self.report(diag::verbose(
            code::rt::PRODUCT_TRACE,
            Boundary::Script,
            format!(
                "PRODUCT[COM={com}] PINT={:?} PINT2={:?} PINT3={:?} PSTR={}B",
                pints[0],
                pints[1],
                pints[2],
                pstr.as_deref().map_or(0, <[u8]>::len)
            ),
        ));
        match com {
           
           
           
           
           
           
           
           
            1 | 2 | 3 => {
                let Some(target) = target else {
                    self.report(diag::recoverable(
                        code::rt::CMD_SLOT,
                        Boundary::Script,
                        format!("PRODUCT[COM={com}] needs a LET array-element target"),
                    ));
                    return Ok(StepOutcome::Continue);
                };
                if com == 2 {
                    self.report_unimplemented_variant(
                        "PRODUCT",
                        "COM=2",
                        "PRODUCT[COM=2] takes the official error-message branch (message text not evidenced)",
                    );
                    return Ok(StepOutcome::Continue);
                }
                let value = match self.var_shape(target.var) {
                    Some((ElemType::Int, _)) => Value::Int(if com == 1 { 0x1F6 } else { 0 }),
                    Some((ElemType::Float, _)) => {
                        Value::Float(if com == 1 { 502.0 } else { 0.0 })
                    }
                    Some((ElemType::Str, _)) => {
                        self.report(diag::recoverable(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            "PRODUCT[COM=1/3] target is not a numeric array element (official errors 0x18b14)",
                        ));
                        return Ok(StepOutcome::Continue);
                    }
                    None => {
                        self.report(diag::recoverable(
                            code::rt::CMD_SLOT,
                            Boundary::Script,
                            format!("PRODUCT[COM={com}] LET target not declared"),
                        ));
                        return Ok(StepOutcome::Continue);
                    }
                };
                self.write_target(st, &target, &value)?;
            }
           
            29 => {
                if let Some(target) = target {
                    self.write_target(st, &target, &Value::Int(0))?;
                }
            }
           
           
           
           
            12 => {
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
           
           
            21 | 24 => {
                let count = match pstr.as_deref() {
                    Some(prefix) => {
                        let files = self.list_asset_dir(prefix);
                        let n = files.len();
                        if let Some(state) = self.other.as_mut() {
                            state.drop_files = files;
                            state.drop_file_num = n as i32;
                        }
                        n
                    }
                    None => {
                        if let Some(state) = self.other.as_mut() {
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
           
           
           
           
           
           
           
            22 => {
               
               
                if let Some(line) = pstr.as_deref() {
                    let preview = &line[..line.len().min(96)];
                    self.report(diag::verbose(
                        code::rt::PRODUCT_TRACE,
                        Boundary::Script,
                        format!(
                            "PRODUCT[COM=22] line={:?}",
                            String::from_utf8_lossy(preview)
                        ),
                    ));
                }
                let codec = self.script_text_codec(st.script_id);
               
                let mut lex = self
                    .other
                    .as_ref()
                    .map(|s| s.scenario_lex)
                    .unwrap_or_default();
                let tokens = pstr
                    .as_deref()
                    .map(|line| {
                        crate::other::scenario::tokenize_stateful(line, codec, &mut lex)
                    })
                    .unwrap_or_default();
                if let Some(state) = self.other.as_mut() {
                    state.scenario_lex = lex;
                }
                if pstr
                    .as_deref()
                    .is_some_and(|line| line.windows(8).any(|w| w == b"03_01_22"))
                {
                    let dump: Vec<String> = tokens
                        .iter()
                        .map(|t| format!("{:#04x}:{}", t.code, String::from_utf8_lossy(&t.text)))
                        .collect();
                    self.report(diag::verbose(
                        code::rt::PRODUCT_TRACE,
                        Boundary::Script,
                        format!("PRODUCT[COM=22] tokens={}", dump.join(" | ")),
                    ));
                }
               
               
                let arrays = self.scenario_token_vars(
                    pints[0].unwrap_or(0),
                    pints[1].unwrap_or(0),
                    pints[2].unwrap_or(0),
                );
                if let Some((str_var, int_var)) = arrays {
                    self.report(diag::verbose(
                        code::rt::PRODUCT_TRACE,
                        Boundary::Script,
                        format!(
                            "PRODUCT[COM=22] outputs {} {:?} / {} {:?}",
                            str_var.display(),
                            self.var_shape(str_var).map(|(_, d)| d),
                            int_var.display(),
                            self.var_shape(int_var).map(|(_, d)| d)
                        ),
                    ));

                   
                   
                   
                    let offset = 0usize;
                    let sdim = self
                        .var_shape(str_var)
                        .and_then(|(_, d)| d.first().copied())
                        .unwrap_or(0);
                    let idim = self
                        .var_shape(int_var)
                        .and_then(|(_, d)| d.first().copied())
                        .unwrap_or(0);
                   
                   
                   
                   
                   
                    if tokens.len() > sdim || tokens.len() > idim {
                        self.report(diag::recoverable(
                            code::rt::VAR_SHAPE,
                            Boundary::Script,
                            format!(
                                "PRODUCT[COM=22] token count {} exceeds the output array's dimension \
                                 STR={sdim} INT={idim};官方写手越界报错误 0x18b14",
                                tokens.len()
                            ),
                        ));
                    }
                    for (i, tok) in tokens.iter().enumerate() {
                        if offset + i < sdim {
                            if let Err(d) = self.store_mut().write(
                                str_var,
                                &[(offset + i) as i64],
                                &Value::Str(tok.text.clone()),
                            ) {
                                self.report(d);
                                break;
                            }
                        }
                        if i < idim {
                            if let Err(d) =
                                self.store_mut()
                                    .write(int_var, &[i as i64], &Value::Int(tok.code))
                            {
                                self.report(d);
                                break;
                            }
                        }
                    }
                } else {
                   
                   
                    self.report_unimplemented_variant(
                        "PRODUCT",
                        "COM=22/vars",
                        "PRODUCT[COM=22] did not locate the token output array\
                         (PINT2/PINT3 未回填,且 ysv 无唯一 STR[1024]+INT[1024] 对);\
                         文本/类型码未写,只返回 token 数",
                    );
                }
                if let Some(target) = target {
                    self.write_target(st, &target, &Value::Int(tokens.len() as i64))?;
                }
            }
           
           
           
           
           
           
           
           
           
           
            23 => {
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
                            if let (Some((src_ty, src_dims)), Some((dst_ty, dst_dims))) =
                                (src_shape, dst_shape)
                            {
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
           
           
           
           
            34 => {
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
           
            51 | 52 => {
                self.report_aligned_stub(
                    "PRODUCT",
                    "COM=51/52 log init / write debuglog.txt: this host has no such debug file; same-shape no-op",
                );
            }
           
            80 | 81 => {
                self.report_aligned_stub(
                    "PRODUCT",
                    "COM=80/81 render-path flag DAT_0087215c: the host's render path is platform-decided; no-op",
                );
            }
           
            100 | 110 => {
                self.report_aligned_stub(
                    "PRODUCT",
                    "COM=100/110 ShowWindow: window lifecycle belongs to the host; no-op",
                );
            }
           
            120 => {
                self.report_unimplemented_variant(
                    "PRODUCT",
                    "COM=120",
                    "PRODUCT[COM=120] ShellExecuteA (opening IE): the host does not run external programs (security policy)",
                );
            }
           
           
            26 | 33 | 36 | 37 | 38 | 10_201 | 10_205 | 21_000 | 21_031 | 0x2776..=0x2779 => {
                let detail = format!(
                    "PRODUCT[COM={com}] branch is evidenced but not implemented (file/dialog/registry tools;\
                     见 docs/formats/v555-commercial.md §7.3)"
                );
                self.report_unimplemented_variant("PRODUCT", &format!("COM={com}"), &detail);
            }
           
           
           
            90 | 1001 | 20_011..=20_014 => {}
            _ => {
                let key = format!("PRODUCT.COM={com}");
                let detail = format!(
                    "PRODUCT[COM={com}] is not among the evidenced branches; the official handler is unknown,\
                     按 no-op 对齐(如需实现请补 REA/trace 后加分支)"
                );
                self.report_aligned_stub(&key, &detail);
            }
        }
        Ok(StepOutcome::Continue)
    }

   
   
   
   
   
   
   
   
   
    fn scenario_token_vars(
        &mut self,
        pint: i64,
        pint2: i64,
        pint3: i64,
    ) -> Option<(VarRef, VarRef)> {
        let records = &self.tables().boot.vars.records;
        let find = |id: u16, ty: u8| {
            records
                .iter()
                .find(|r| r.var_id == id && r.value_type == ty)
                .map(|r| (r.var_id, r.dims.clone()))
        };
        let mut pair: Option<((u16, Vec<u32>), (u16, Vec<u32>))> = None;
        for cand in [pint, pint.saturating_sub(4)] {
            let Ok(sid) = u16::try_from(cand) else {
                continue;
            };
            let Some((s, sdims)) = find(sid, 3) else {
                continue;
            };
            if sdims.as_slice() != [1024] {
                continue;
            }
            for iid in [
                sid.saturating_add(1),
                sid.saturating_add(4),
                sid.saturating_add(5),
            ] {
                if let Some((i, idims)) = find(iid, 1) {
                    if idims.as_slice() == [1024] {
                        pair = Some(((s, sdims.clone()), (i, idims)));
                        break;
                    }
                }
            }
            if pair.is_some() {
                break;
            }
        }
        if pair.is_none() {
            if let (Ok(sid), Ok(iid)) = (u16::try_from(pint2), u16::try_from(pint3)) {
                if let (Some((s, sdims)), Some((i, idims))) = (find(sid, 3), find(iid, 1)) {
                    if sdims.len() == 1 && idims.len() == 1 {
                        pair = Some(((s, sdims), (i, idims)));
                    }
                }
            }
        }
        if pair.is_none() {
            for w in records.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                if a.value_type == 3
                    && a.dims.as_slice() == [1024]
                    && b.value_type == 1
                    && b.dims.as_slice() == [1024]
                {
                    pair = Some(((a.var_id, a.dims.clone()), (b.var_id, b.dims.clone())));
                    break;
                }
            }
        }
        let ((sid, sdims), (iid, idims)) = pair?;
        for (id, ty, dims) in [(sid, 3u8, sdims), (iid, 1u8, idims)] {
            let et = ElemType::from_code(ty)?;
            let dims: Vec<usize> = dims.iter().map(|&d| d as usize).collect();
            self.store_mut().declare_if_absent(
                VarRef::new(VarSpace::for_elem(et), id),
                et,
                &dims,
                &et.default_value(),
            );
        }
        Some((
            VarRef::new(VarSpace::Dollar, sid),
            VarRef::new(VarSpace::At, iid),
        ))
    }
}
