use super::*;
impl GfxState {
    pub fn on_domain(
        &mut self,
        domain: Domain,
        name: &str,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.invalidate_frame();
        self.frame = frame;

        self.cur_call = script.zip(pc);
        self.cur_call_cmd.clear();
        self.cur_call_cmd.push_str(name);
        trace_domain_call(domain, name, args, frame, self.cur_call);
        match domain {
            Domain::Graphics => self.dispatch(name, args),
            Domain::Window => self.dispatch_window(name, args),
            Domain::Movie => self.dispatch_movie(name, args),
            Domain::Menu => self.dispatch_menu(name, args),
            _ => {}
        }
        self.cur_call = None;
    }

    pub fn flush_pending_ea(&mut self) {
        let mut changed = Vec::new();
        for node in self.nodes.values_mut() {
            if !node.layer.has_pending_ea() {
                continue;
            }
            let layer = Arc::make_mut(&mut node.layer);
            if layer.flush_pending_ea() {
                changed.push(layer.id.clone());
            }
        }
        for id in changed {
            self.invalidate_order(&id);
        }
    }

    pub fn on_event(&mut self, ev: &VmEvent) {
        self.invalidate_frame();
        match ev {
            VmEvent::FrameStart { frame } => {
                self.frame = *frame;
                self.frame_start_seq = self.texture_seq;

                self.diags.clear();
                self.last_diag_key = None;
                self.diags_rev = self.diags_rev.wrapping_add(1);

                self.last_screen_capture = None;

                if self.config.compact_image_log {
                    self.compact_baked_image_log();
                }
                self.retry_deferred_image_ops();
            }
            VmEvent::FrameEnd { frame } => {
                self.frame = *frame;
                self.flush_pending_ea();
                self.flush_pending_removals();
                self.retire_orphan_copies();
                self.retire_frozen_pixels();
            }
            VmEvent::Text { frame, id, bytes } => {
                self.frame = *frame;
                self.current_text = text_layer_path(id);
                let pending = self.text_pending.get_or_insert_with(TextPending::default);
                pending.bytes.extend_from_slice(bytes);

                pending.flags = None;
                pending.style = self.style.clone();
                pending.frame = *frame;
            }
            VmEvent::DomainCall {
                frame,
                domain,
                name,
                args,
                script,
                pc,
            } => {
                self.frame = *frame;

                self.cur_call = script.zip(*pc);
                self.cur_call_cmd.clear();
                self.cur_call_cmd.push_str(name);
                trace_domain_call(*domain, name, args, *frame, self.cur_call);
                match domain {
                    Domain::Graphics => self.dispatch(name, args),
                    Domain::Window => self.dispatch_window(name, args),
                    Domain::Movie => self.dispatch_movie(name, args),

                    _ => {}
                }
                self.cur_call = None;
            }
            _ => {}
        }
    }

    pub(crate) fn keyword_name(
        &self,
        table: &[Option<std::rc::Rc<str>>],
        slot: u8,
    ) -> Option<std::rc::Rc<str>> {
        table.get(usize::from(slot)).cloned().flatten()
    }

    pub(crate) fn dispatch_menu(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "MENU" => {
                let mut id: Option<Vec<u8>> = None;
                let mut entry = MenuEntry::default();
                for a in args {
                    let Some(pname) = self.menu_names.get(usize::from(a.slot)).cloned().flatten() else {
                        self.arg_slot_missing("MENU", a.slot);
                        continue;
                    };
                    match &*pname {
                        "ID" => match &a.value {
                            Value::Str(bytes) => id = Some(bytes.clone()),
                            other => self.arg_type("MENU", &pname, "string", other),
                        },
                        "NAME" => match &a.value {
                            Value::Str(bytes) => entry.name = Some(bytes.clone()),
                            other => self.arg_type("MENU", &pname, "string", other),
                        },
                        "E" => entry.enabled = int_arg(&a.value),
                        "A" => entry.alpha = int_arg(&a.value),
                        "Z" => entry.z = int_arg(&a.value),
                        "CHECK" => entry.check = int_arg(&a.value),
                        "CODE" => entry.code = int_arg(&a.value),
                        other => self.push_diag(
                            "MENU",
                            error::unimplemented(
                                error::code::PARAM_NONVISUAL,
                                format!("MENU argument `{other}` is unclassified"),
                            ),
                        ),
                    }
                }
                let Some(id) = id else {
                    self.push_diag("MENU", error::recoverable(error::code::ARG_MISSING, "MENU missing ID"));
                    return;
                };

                let slot = self.menu.entry(id).or_default();
                if entry.name.is_some() {
                    slot.name = entry.name;
                }
                if entry.enabled.is_some() {
                    slot.enabled = entry.enabled;
                }
                if entry.alpha.is_some() {
                    slot.alpha = entry.alpha;
                }
                if entry.z.is_some() {
                    slot.z = entry.z;
                }
                if entry.check.is_some() {
                    slot.check = entry.check;
                }
                if entry.code.is_some() {
                    slot.code = entry.code;
                }
            }
            "MENUEND" => {
                for a in args {
                    let Some(pname) = self.menu_names.get(usize::from(a.slot)).cloned().flatten() else {
                        continue;
                    };
                    if &*pname == "ID" {
                        if let Value::Str(bytes) = &a.value {
                            self.menu.remove(bytes);
                        }
                    }
                }
            }
            other => self.push_diag(
                other,
                error::unimplemented(
                    error::code::COMMAND_UNIMPLEMENTED,
                    "menu domain commands are not wired (MENU* beyond MENU/MENUEND has no host state machine yet)",
                ),
            ),
        }
    }

    pub(crate) fn dispatch(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "CG" => self.apply_cg(args),
            "CGACT" => self.apply_cgact(args),
            "CGEND" => self.apply_cgend(args),
            "FONT" => self.apply_font(args),

            "CGINFO" | "FONTINFO" => {}
            other => {
                if !self.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!("command `{other}` is not in the project's ysc table; argument names cannot be resolved"),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(
                        error::code::COMMAND_UNIMPLEMENTED,
                        "graphics domain command not wired (unused by the first screen)",
                    ),
                );
            }
        }
    }

    pub(crate) fn dispatch_window(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "WINDOW" => self.apply_window(args),
            "WINDOWEND" => self.apply_windowend(args),

            "WINDOWINFO" => {}
            other => {
                if !self.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!(
                                "window domain command `{other}` is not in the project's ysc table"
                            ),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(
                        error::code::COMMAND_UNIMPLEMENTED,
                        "window domain command not wired",
                    ),
                );
            }
        }
    }

    pub(crate) fn dispatch_movie(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "YMV" => self.apply_ymv(args),
            "YMVEND" => self.apply_ymvend(args),
            "YMVINFO" => {}

            "MOVIE" | "MOVIEEND" | "MOVIEINFO" => {}
            other => {
                if !self.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!(
                                "movie domain command `{other}` is not in the project's ysc table"
                            ),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(
                        error::code::COMMAND_UNIMPLEMENTED,
                        "movie domain command not wired",
                    ),
                );
            }
        }
    }

    pub(crate) fn diag_at(&self) -> Option<error::DiagAt> {
        let (script, pc) = self.cur_call?;
        Some(error::DiagAt {
            script: format!("s{script}"),
            pc,
            cmd: Some(self.cur_call_cmd.clone()),
        })
    }

    pub fn push_diag(&mut self, command: &str, d: Diag) {
        self.diags_rev = self.diags_rev.wrapping_add(1);

        let same_as_last = self
            .last_diag_key
            .as_ref()
            .is_some_and(|k| k.0 == d.code.as_ref() && k.1 == command && k.2 == d.detail);
        if same_as_last {
            let cur = self.cur_call;
            let label = cur.map(|(script, _)| self.script_label(script));
            if let Some(key) = self.last_diag_key.as_ref() {
                if let Some(existing) = self.diags.get_mut(&**key) {
                    existing.count = existing.count.saturating_add(1);

                    if let (Some(label), Some((_, pc))) = (label, cur) {
                        note_at(existing, &label, pc, &self.cur_call_cmd);
                    }
                    return;
                }
            }
        }
        let at = self.diag_at();
        let key: std::rc::Rc<(String, String, String)> =
            std::rc::Rc::new((d.code.to_string(), command.to_string(), d.detail.clone()));
        match self.diags.get_mut(&*key) {
            Some(existing) => {
                existing.count = existing.count.saturating_add(1);
                if let Some(at) = at {
                    existing.push_at(&at);
                }
            }
            None => {
                let mut frame_diag = error::FrameDiag::new(
                    d.code.to_string(),
                    d.severity,
                    command,
                    d.detail.clone(),
                );
                if let Some(at) = at {
                    frame_diag.push_at(&at);
                }
                self.diags.insert(std::rc::Rc::clone(&key), frame_diag);
            }
        }
        self.last_diag_key = Some(key);
    }
}
