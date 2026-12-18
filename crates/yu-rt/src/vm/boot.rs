use super::*;
impl Vm {
    pub fn boot(src: Box<dyn yu_vfs::DataSource>, cfg: BootConfig) -> Result<Self, Diag> {
        Self::boot_with_aux(src, None, cfg)
    }

    pub fn boot_with_aux(
        src: Box<dyn yu_vfs::DataSource>,
        aux: Option<Box<dyn yu_vfs::DataSource>>,
        cfg: BootConfig,
    ) -> Result<Self, Diag> {
        Self::boot_inner(src, aux, cfg)
    }

    pub(crate) fn boot_inner(
        src: Box<dyn yu_vfs::DataSource>,
        aux: Option<Box<dyn yu_vfs::DataSource>>,
        cfg: BootConfig,
    ) -> Result<Self, Diag> {
        let mut tables = if cfg.yscf_lenient {
            TableSet::load_lenient(src.as_ref(), cfg.script_key)?
        } else {
            TableSet::load(src.as_ref(), cfg.script_key)?
        };
        let semantics = crate::semantics::SemanticProfile::from_boot(&tables.boot);
        let handler_of = crate::vm::handlers::build_handler_table(&tables.boot.yscm, &semantics);
        let param_plans = build_param_plans(&tables.boot.yscm);
        let param_names = tables
            .boot
            .yscm
            .commands
            .iter()
            .map(|cmd| {
                cmd.params
                    .iter()
                    .map(|p| p.name.clone())
                    .collect::<Rc<[String]>>()
            })
            .collect();

        let entry_name = match yu_format::Codec::Cp932.encode(&cfg.entry_label, b"entry") {
            Ok(bytes) => bytes,
            Err(_) => cfg.entry_label.as_bytes().to_vec(),
        };
        let label = tables
            .boot
            .labels
            .get_bytes(&entry_name)
            .ok_or_else(|| {
                diag::fatal(
                    code::rt::LABEL,
                    Boundary::Script,
                    format!(
                        "entry label `{}` is not in the project's ysl.ybn (refusing to start)",
                        cfg.entry_label
                    ),
                )
                .at_table("ysl.ybn")
            })?
            .clone();
        let script_id = label.script_id as u32;
        let pc = label.pc;
        {
            let script = tables.load_script(src.as_ref(), script_id)?;
            if pc as usize >= script.group_count() {
                return Err(diag::fatal(
                    code::rt::LABEL,
                    Boundary::Script,
                    format!(
                        "entry label `{}` points to s{script_id} pc={pc}, but the script has only {} groups",
                        cfg.entry_label,
                        script.group_count()
                    ),
                )
                .at_table("ysl.ybn"));
            }
        }

        let sys_count = tables.boot.sysvars.len() as u16;
        let screen = (tables.boot.config.width, tables.boot.config.height);
        let binding = InputBinding::from_sysvars(&tables.boot.sysvars);

        let text_total: i64 = {
            let total: u64 = tables
                .boot
                .scripts
                .entries
                .iter()
                .map(|e| u64::from(e.text_count))
                .filter(|n| *n != u64::from(u32::MAX))
                .sum();
            total.min(i64::MAX as u64) as i64
        };

        let handler_len = handler_of.len();
        let command_hits = CommandHits::new(handler_len);

        let mut vm = Vm {
            src,
            aux,
            tables,
            semantics,
            data_loose: false,
            label_cache: rustc_hash::FxHashMap::default(),
            scheduler: Scheduler::new(),
            store: {
                let mut store = VariableStore::new();
                store.partial_index = semantics.partial_index;
                store
            },
            exec: rustc_hash::FxHashMap::default(),
            exec_slot: None,
            exec_slot_seq: u64::MAX,
            input: InputState::new(),
            binding,
            graphics_host: None,
            sound_host: None,
            scriptpos_wire: crate::scriptpos::WIRE_GOSUB_U8,
            save_host: None,
            registry_host: None,
            events: Vec::new(),
            diags: MemorySink::new(),
            pending_effects: Vec::new(),
            script_errors: Vec::new(),
            frame: 0,
            now_ms: cfg.start_ms,
            live_clock: None,
            start_ms: cfg.start_ms,
            local_time: cfg.local_time,
            frame_ms: cfg.frame_ms,
            fps: cfg.fps,
            skip: false,
            sys_count,
            text_total,
            screen,
            debug_mode: cfg.debug_mode,
            argv: cfg.argv,
            screen_color: cfg.screen_color,
            paths: cfg.paths,
            save_root: cfg.save_root,
            system_root: cfg.system_root,
            media_readonly: cfg.media_readonly,
            os_sound: cfg.os_sound,
            dx_mode: cfg.dx_mode,
            math3d_position_scale: cfg.math3d_position_scale,
            window_init_pos: cfg.window_init_pos,
            save_path_type: cfg.save_path_type,
            disk_free_bytes: cfg.disk_free_bytes,
            rng: crate::rng::Mt19937::new(cfg.rng_seed),
            record_events: cfg.record_events,
            record_command_state: false,
            command_state_fingerprint: None,
            command_limit: None,
            handler_of,
            param_plans,
            param_names,
            compiled: Vec::new(),
            eval_scratch: Vec::new(),
            str_scratch: Vec::new(),
            call_ret_scratch: Vec::new(),
            domain_args_scratch: Vec::new(),
            decode_cache: rustc_hash::FxHashMap::default(),
            decode_cache_entries: 0,
            texts: BTreeMap::new(),
            text: crate::text::TextState::with_codec(cfg.display.default),
            text_layer_probe: None,
            script_codec: cfg.codecs.script,
            sjis_lead_remap: cfg.sjis_lead_remap,
            name_codec: cfg.codecs.name,
            display: cfg.display,
            translation: cfg.translation,
            menu_code: 0,
            window_exec_max: 0,
            window_exec_min: 0,
            window_exec_close: 0,
            window_exec_caption: 0,
            executed: 0,
            command_hits,
            unfused: false,
            hit_mark: vec![0u64; handler_len],
            prof_commands: false,
            prof_ns: vec![0u64; handler_len],
            prof_calls: 0,
            fused_commands: None,
            aot_stats: AotStats::default(),
            native_profile: None,
            #[cfg(yu_aot)]
            archive_compatible: Default::default(),
            prof_sample: 32,
            prof_hits: vec![0u64; handler_len],
            globals_restore: Vec::new(),
            last_global_restore: vec![None; GLOBAL_RESTORE_KEYS],
            varact_calls: 0,
            varact_init_calls: 0,
            varact_type_calls: 0,
            restore_skips: 0,
            restore_rows: 0,
            prof_varact_sites: BTreeMap::new(),
            prof_sites: rustc_hash::FxHashMap::default(),
            varact_ops: [0; 8],
            varact_bytes: 0,
            script_slot_hits: 0,
            script_error_reported: false,
            dialogs: Vec::new(),
            next_dialog_id: 1,
            clipboard: Vec::new(),
            other: None,
            drop_files: Vec::new(),
            last_text_lines: 0,
            command_enable: vec![1u8; 128],
            unimplemented_cmds: BTreeMap::new(),
            unimplemented_reported: std::collections::BTreeSet::new(),
            aligned_stub_reported: std::collections::BTreeSet::new(),
            taskinfo_type_reported: std::collections::BTreeSet::new(),
            window_payload_reported: std::collections::BTreeSet::new(),
            event_capacity: DEFAULT_EVENT_CAPACITY,
            events_dropped: 0,
            cur_script: script_id,
            cur_pc: pc,
            cur_task: MAIN_TASK_ID.to_string(),
            cur_task_seq: u64::MAX,
            task_view: Vec::new(),
            asset_size_cache: FxHashMap::default(),
            movie_meta_cache: FxHashMap::default(),
            movie: MovieState::default(),
            movie_host: None,
        };
        vm.apply_global_initial_values();
        let restore = vm.build_globals_restore();
        vm.globals_restore = restore;
        vm.apply_script_locals(script_id);

        vm.exec.insert(
            MAIN_TASK_ID.to_string(),
            Box::new(ExecState::new(script_id, pc)),
        );
        vm.scheduler.spawn(TaskSeed::main(script_id, pc));
        vm.events.push(VmEvent::TaskSpawn {
            frame: 0,
            id: MAIN_TASK_ID.to_string(),
            script: script_id,
            pc,
            enabled: true,
            main: true,
        });

        Ok(vm)
    }

    pub(crate) fn ysv_init_value(&mut self, r: &VarRecord, ty: ElemType, script_id: u32) -> Value {
        if let Some(raw) = r.str_init_bytes().filter(|_| r.str_init_needs_eval()) {
            return match self.eval_init_expr(raw, script_id) {
                Ok(v) => crate::expr::ParamTy::Str.coerce(v),
                Err(d) => {
                    self.report(d);
                    Value::Str(Vec::new())
                }
            };
        }
        r.init_value().unwrap_or_else(|| ty.default_value())
    }

    pub(crate) fn eval_init_expr(&mut self, raw: &[u8], script_id: u32) -> Result<Value, Diag> {
        let instrs = self.decoded_window(raw)?;
        if let Some(var) = crate::expr::single_value_var(&instrs) {
            let st = ExecState::new(script_id, 0);
            let mut access = VmAccess { vm: self, st: &st };
            return access.read(var, &[]);
        }
        let mut stack = std::mem::take(&mut self.eval_scratch);
        let st = ExecState::new(script_id, 0);
        let mut access = VmAccess { vm: self, st: &st };
        let r = Evaluator::with_codec(&mut access, self.script_codec)
            .eval_value_instrs(&instrs, &mut stack);
        self.eval_scratch = stack;
        r
    }

    pub(crate) fn apply_global_initial_values(&mut self) {
        let sys_count = self.sys_count;
        let records: Vec<_> = self
            .tables
            .boot
            .vars
            .records
            .iter()
            .filter(|r| matches!(r.kind, 1 | 3))
            .cloned()
            .collect();
        for r in records {
            let Some(ty) = r.elem_type() else { continue };
            if r.var_id < sys_count {
                continue;
            }
            let dims: Vec<usize> = r.dims.iter().map(|&d| d as usize).collect();
            let init = self.ysv_init_value(&r, ty, 0);
            self.store.declare(
                VarRef::new(VarSpace::for_elem(ty), r.var_id),
                ty,
                &dims,
                &init,
            );
        }
    }

    pub(crate) fn build_globals_restore(&mut self) -> Vec<GlobalRestore> {
        let sys_count = self.sys_count;
        let records: Vec<_> = self
            .tables
            .boot
            .vars
            .records
            .iter()
            .filter(|r| r.kind == 1 && r.var_id >= sys_count)
            .cloned()
            .collect();
        let mut out = Vec::with_capacity(records.len());
        for r in records {
            let Some(ty) = r.elem_type() else { continue };
            let init = self.ysv_init_value(&r, ty, 0);
            let family = match r.value_type {
                2 => 1,
                3 => 2,
                _ => 0,
            };
            out.push(GlobalRestore {
                var: VarRef::new(VarSpace::for_elem(ty), r.var_id),
                ty,
                dims: r.dims.iter().map(|&d| d as usize).collect(),
                init,
                group: r.group,
                family,
            });
        }
        out
    }

    pub(crate) fn apply_script_locals(&mut self, script_id: u32) {
        let records: Vec<_> = self
            .tables
            .boot
            .vars
            .locals_of(script_id as u16)
            .cloned()
            .collect();
        for r in records {
            let Some(ty) = r.elem_type() else { continue };
            let dims: Vec<usize> = r.dims.iter().map(|&d| d as usize).collect();
            let init = self.ysv_init_value(&r, ty, script_id);

            self.store.declare_if_absent(
                VarRef::new(VarSpace::for_elem(ty), r.var_id),
                ty,
                &dims,
                &init,
            );
        }
    }
}
