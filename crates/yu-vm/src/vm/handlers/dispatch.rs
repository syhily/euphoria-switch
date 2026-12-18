use super::*;

impl Vm {
    pub(crate) fn reference_slot_names(cmd: &str) -> Option<&'static str> {
        match cmd {
            "SAVE" => Some("SET"),
            "LOAD" | "FILEINFO" | "SOUNDINFO" => Some("LET"),
            _ => None,
        }
    }

    pub(crate) fn eval_arg_windows(&mut self, st: &mut ExecState, cmd: &Cmd) -> Vec<ArgValue> {
        let mut args = Vec::with_capacity(cmd.windows.len());
        self.eval_arg_windows_into(st, cmd, &mut args);
        args
    }

    pub(crate) fn eval_arg_windows_into(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
        args: &mut Vec<ArgValue>,
    ) {
        args.clear();
        let ref_name = Self::reference_slot_names(&cmd.name);
        let ref_slots: smallvec::SmallVec<[u8; 4]> = ref_name
            .map(|want| {
                self.tables()
                    .boot
                    .yscm
                    .command(cmd.opcode)
                    .map(|c| {
                        c.params
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| p.name == want)
                            .map(|(i, _)| i as u8)
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default();

        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }

            if w.eval_fails {
                continue;
            }
            if ref_slots.contains(&w.rec.kind) {
                if let Ok(lv) = self.eval_lvalue_window(st, w) {
                    let var = self.canonical_var(lv.var);
                    if let Ok(v) = self.read_var(st, var, &lv.indices) {
                        args.push(ArgValue::with_ref(w.rec.kind, v, var));
                        continue;
                    }
                }
            }
            if let Ok(v) = self.eval_window(st, w) {
                let comp = w.rec.slot >> 8;

                if matches!(comp, 3 | 4) && cmd.name != "CG" {
                    self.report_unimplemented_variant(
                        &cmd.name,
                        "compound",
                        "compound *= /= on a command argument needs the live property                          (0x426f14); the argument is skipped",
                    );
                    continue;
                }
                let (value, offset) = compose_window_arg(comp, v);
                let mut arg = ArgValue::new(w.rec.kind, value);
                arg.offset = offset;
                arg.compound = comp as u8;
                args.push(arg);
            }
        }
    }

    pub(crate) fn domain_uses_generic_args(&self, kind: HandlerKind, cmd: &Cmd) -> bool {
        let HandlerKind::Domain(domain) = kind else {
            return false;
        };
        match domain {
            Domain::System if matches!(cmd.name.as_str(), "INPUT" | "MOUSE") => false,
            Domain::Sound if cmd.name == "SOUNDINFO" && self.sound_host.is_some() => false,
            Domain::Save
                if self.save_host.is_some()
                    && matches!(cmd.name.as_str(), "SAVE" | "LOAD" | "SAVEEND") =>
            {
                false
            }
            _ => true,
        }
    }

    pub(crate) fn dispatch(
        &mut self,
        st: &mut ExecState,
        task: &mut crate::task::TaskNode,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let kind = self
            .handler_of
            .get(cmd.opcode as usize)
            .copied()
            .unwrap_or(HandlerKind::Unknown);

        let reuse_for_domain = self.domain_uses_generic_args(kind, cmd);
        let mut domain_args: Option<Vec<ArgValue>> = None;
        if self.record_events {
            let args = self.eval_arg_windows(st, cmd);
            let for_command = if reuse_for_domain {
                domain_args = Some(args.clone());
                args
            } else {
                args
            };
            self.record_command(st, cmd, for_command);
        } else {
            self.record_command(st, cmd, Vec::new());
        }

        let script_id = st.script_id;
        let result = if let Some(result) = self.other_intercept_command(st, cmd) {
            result
        } else {
            self.invoke_handler(kind, st, task, cmd, domain_args)
        };
        if self.record_command_state {
            self.emit_command_state(st, task, cmd, script_id);
        }
        result
    }

    #[inline(always)]
    pub(crate) fn invoke_handler(
        &mut self,
        kind: HandlerKind,
        st: &mut ExecState,
        task: &mut crate::task::TaskNode,
        cmd: &Cmd,
        mut domain_args: Option<Vec<ArgValue>>,
    ) -> Result<StepOutcome, VmError> {
        match kind {
            HandlerKind::Gosub => self.op_gosub(st, cmd),
            HandlerKind::Return => self.op_return(st, cmd),
            HandlerKind::Go => self.op_go(st, cmd),
            HandlerKind::If => self.op_if(st, cmd),
            HandlerKind::Else => self.op_else(st, cmd),
            HandlerKind::Ifblend => self.op_ifblend(st, cmd),
            HandlerKind::Ifend => self.op_ifend(st, cmd),
            HandlerKind::Ifbreak => self.op_ifbreak(st, cmd),
            HandlerKind::Ifcontinue => self.op_ifcontinue(st, cmd),
            HandlerKind::Loop => self.op_loop(st, cmd),
            HandlerKind::Loopend => self.op_loopend(st, cmd),
            HandlerKind::Loopbreak => self.op_loopbreak(st, cmd),
            HandlerKind::Loopcontinue => self.op_loopcontinue(st, cmd),
            HandlerKind::Wait => self.op_wait(st, task, cmd),
            HandlerKind::Fps => self.op_fps(st, cmd),
            HandlerKind::End => self.op_end(st, cmd),
            HandlerKind::Let => self.op_let(st, cmd),
            HandlerKind::Declare => self.op_declare(st, cmd),
            HandlerKind::Varinfo => self.op_varinfo(st, cmd),
            HandlerKind::Varact => self.op_varact(st, cmd),
            HandlerKind::Math => self.op_math(st, cmd),
            HandlerKind::Task => self.op_task(st, task, cmd),
            HandlerKind::Taskend => self.op_taskend(st, task, cmd),
            HandlerKind::Taskinfo => self.op_taskinfo(st, task, cmd),
            HandlerKind::Systeminfo => self.op_systeminfo(st, cmd),
            HandlerKind::Fileinfo => self.op_fileinfo(st, cmd),
            HandlerKind::Math3d => self.op_math3d(st, cmd),
            HandlerKind::Cginfo => self.op_info(st, cmd, "CGINFO"),
            HandlerKind::Fontinfo => self.op_info(st, cmd, "FONTINFO"),
            HandlerKind::Windowinfo => self.op_info(st, cmd, "WINDOWINFO"),
            HandlerKind::Ymvinfo => self.op_info(st, cmd, "YMVINFO"),
            HandlerKind::Ymv => self.op_ymv(st, cmd),
            HandlerKind::Movie => self.op_movie(st, cmd),
            HandlerKind::Movieend => self.op_movieend(st, cmd),
            HandlerKind::Movieinfo => self.op_movieinfo(st, cmd),
            HandlerKind::Text => self.op_text(st, cmd),
            HandlerKind::TextOut => self.op_text_out(st, cmd),
            HandlerKind::Word => self.op_word(st, cmd),
            HandlerKind::ReturnCode => self.op_returncode(st, cmd),
            HandlerKind::Textinfo => self.op_textinfo(st, cmd),
            HandlerKind::Labelinfo => self.op_labelinfo(st, cmd),
            HandlerKind::Dialog => self.op_dialog(st, cmd),
            HandlerKind::Clipact => self.op_clipact(st, cmd),
            HandlerKind::Clipinfo => self.op_clipinfo(st, cmd),
            HandlerKind::ErrorTable => self.op_error(st, cmd),
            HandlerKind::Reginfo => self.op_reginfo(st, cmd),
            HandlerKind::Csv => self.op_csv(st, cmd),
            HandlerKind::Csvinfo => self.op_csvinfo(st, cmd),
            HandlerKind::NoopEval => {
                for w in &cmd.windows {
                    if w.rec.length == 0 {
                        continue;
                    }

                    let _ = self.eval_window(st, w);
                }
                Ok(StepOutcome::Continue)
            }

            HandlerKind::Noop => Ok(StepOutcome::Continue),

            HandlerKind::ScriptError => {
                self.note_script_slot();
                if !self.script_error_reported() {
                    self.mark_script_error_reported();
                    self.report(diag::recoverable(
                        code::rt::SCRIPT_ERROR,
                        Boundary::Script,
                        format!(
                            "command `{}` is not covered by the official dispatch table and falls to the default slot 0x459e90:\
                             official reports [Internal Error] A script execution error occurred.\
                             (yse 0xdbbd2) and returns -1 (yields this frame without terminating task; DIV-RT-043)",
                            cmd.name
                        ),
                    ));
                }
                Ok(StepOutcome::Yield)
            }
            HandlerKind::Domain(domain) => {
                if domain == Domain::System {
                    match cmd.name.as_str() {
                        "INPUT" => return self.op_input(st, cmd),
                        "MOUSE" => return self.op_mouse(st, cmd),

                        "SYSTEM" if self.semantics().is_v555_family() => {
                            self.apply_system_screen(st, cmd);
                        }
                        _ => {}
                    }
                }

                if domain == Domain::Sound && cmd.name == "SOUNDINFO" && self.sound_host.is_some() {
                    return self.op_soundinfo(st, cmd);
                }

                if domain == Domain::Save && self.save_host.is_some() {
                    match cmd.name.as_str() {
                        "SAVE" => return self.op_save(st, cmd),
                        "LOAD" => return self.op_load(st, cmd),
                        "SAVEEND" => return self.op_saveend(st, cmd),
                        _ => {}
                    }
                }

                if domain == Domain::Graphics && cmd.name == "FONT" {
                    let args = domain_args
                        .take()
                        .unwrap_or_else(|| self.eval_arg_windows(st, cmd));
                    self.apply_text_font(cmd, &args);
                    self.emit_domain_borrowed(domain, &cmd.name, args);
                    return Ok(StepOutcome::Continue);
                }

                if domain_args.is_none()
                    && !self.record_events
                    && matches!(domain, Domain::Graphics | Domain::Window)
                    && self.graphics_host.is_some()
                {
                    let mut scratch = std::mem::take(&mut self.domain_args_scratch);
                    self.eval_arg_windows_into(st, cmd, &mut scratch);
                    if domain == Domain::Graphics && cmd.name == "CG" {
                        self.note_cg_asset_size(cmd, &scratch);
                    }
                    self.emit_domain_slice(domain, &cmd.name, &scratch);
                    scratch.clear();
                    self.domain_args_scratch = scratch;
                    return Ok(StepOutcome::Continue);
                }

                let args = domain_args
                    .take()
                    .unwrap_or_else(|| self.eval_arg_windows(st, cmd));
                if domain == Domain::Graphics && cmd.name == "CG" {
                    self.note_cg_asset_size(cmd, &args);
                }
                self.emit_domain_borrowed(domain, &cmd.name, args);

                let handled = (self.graphics_host.is_some()
                    && matches!(domain, Domain::Graphics | Domain::Window))
                    || (self.graphics_host.is_some()
                        && domain == Domain::Menu
                        && matches!(cmd.name.as_str(), "MENU" | "MENUEND"))
                    || (self.graphics_host.is_some()
                        && domain == Domain::Movie
                        && cmd.name == "YMVEND")
                    || (self.sound_host.is_some()
                        && domain == Domain::Sound
                        && matches!(cmd.name.as_str(), "SOUND" | "SOUNDEND"))
                    || (self.save_host.is_some()
                        && matches!(cmd.name.as_str(), "FILEACT" | "FILEINFO"));
                if !handled {
                    if matches!(cmd.name.as_str(), "MIDI" | "MIDIEND" | "MIDIINFO" | "CDDA") {
                        self.report_aligned_stub(
                            &cmd.name,
                            "the official 0.495 handler is an empty stub (0x44aa40/0x44aa60/0x44aa80,\
                             CDDA 0x429fb0), same-shape alignment: emits domain event only, no media output (sound ledger N0-10)",
                        );
                    } else if domain == Domain::System {
                        self.report_aligned_stub(
                            &cmd.name,
                            "SYSTEM arguments are host window/process policy (screensaver, background execution, client-area size,\
                             timers), no script-visible return; kernel emits domain events only (domain-event contract §9)",
                        );
                    } else if domain == Domain::Emote {
                        self.report_unimplemented(
                            &cmd.name,
                            "E-mote domain: deferred (master) (roadmap B9, owner-ordered hold);\
                             semantics belong to the E-mote runtime, outside the kernel boundary",
                        );
                    } else {
                        self.report_unimplemented(
                            &cmd.name,
                            "domain command not wired: the semantics belong to the host domain state machine (domain boundaries in \
                             crates/yu-vm/docs/domain-event-contracts.md §9)",
                        );
                    }
                }
                Ok(StepOutcome::Continue)
            }
            HandlerKind::Unknown => {
                self.report_unimplemented(
                    &cmd.name,
                    "the command has no handler (no manual page or semantics not evidenced)",
                );
                Ok(StepOutcome::Continue)
            }
        }
    }
}
