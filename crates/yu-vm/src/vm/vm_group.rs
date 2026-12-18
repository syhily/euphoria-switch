use super::*;

pub struct Vm {
    pub(super) src: Box<dyn yu_vfs::DataSource>,

    pub(super) aux: Option<Box<dyn yu_vfs::DataSource>>,
    pub(super) tables: TableSet,

    pub(super) semantics: crate::semantics::SemanticProfile,
    pub(super) data_loose: bool,

    pub(crate) label_cache: rustc_hash::FxHashMap<(u32, u32), LabelTarget>,
    pub(super) scheduler: Scheduler,
    pub(super) store: VariableStore,

    pub(super) exec: rustc_hash::FxHashMap<String, Box<ExecState>>,

    pub(super) exec_slot: Option<(String, Box<ExecState>)>,

    pub(super) exec_slot_seq: u64,
    pub(super) input: InputState,
    pub(super) binding: InputBinding,

    pub(super) graphics_host: Option<Box<dyn crate::event::GraphicsHost>>,

    pub(super) sound_host: Option<Box<dyn crate::event::SoundHost>>,

    pub(super) save_host: Option<Box<dyn crate::event::SaveHost>>,

    pub(super) scriptpos_wire: crate::scriptpos::ScriptPosWire,

    pub(super) registry_host: Option<Box<dyn crate::event::RegistryHost>>,
    pub(super) events: Vec<VmEvent>,
    pub(super) diags: Vec<Diag>,
    pub(super) pending_effects: Vec<Effect>,
    pub(super) script_errors: Vec<String>,
    pub(super) frame: u64,
    pub(super) now_ms: u32,

    pub(super) live_clock: Option<HostClock>,
    pub(super) start_ms: u32,

    pub(super) local_time: Option<HostLocalTime>,
    pub(super) frame_ms: u32,
    pub(super) fps: u32,
    pub(super) skip: bool,
    pub(super) sys_count: u16,

    pub(super) text_total: i64,
    pub(super) screen: (u32, u32),
    pub(super) debug_mode: bool,
    pub(super) argv: Vec<Vec<u8>>,
    pub(super) screen_color: u32,
    pub(super) paths: HostPaths,

    pub(super) save_root: Option<std::path::PathBuf>,
    pub(super) system_root: Option<std::path::PathBuf>,
    pub(super) media_readonly: bool,
    pub(super) os_sound: bool,
    pub(super) dx_mode: u32,

    pub(super) math3d_position_scale: f64,
    pub(super) window_init_pos: i64,

    pub(super) save_path_type: i64,

    pub(super) disk_free_bytes: Option<u64>,

    pub(super) rng: crate::rng::Mt19937,
    pub(super) record_events: bool,
    pub(super) record_command_state: bool,
    pub(super) command_state_fingerprint: Option<(u64, String)>,
    pub(super) command_limit: Option<u64>,

    pub(super) handler_of: Vec<crate::vm::handlers::HandlerKind>,

    pub(super) param_plans: Vec<Vec<(usize, crate::expr::ParamTy)>>,
    pub(super) param_names: Vec<Rc<[String]>>,

    pub(super) compiled: Vec<Option<CompiledScript>>,

    pub(super) eval_scratch: Vec<crate::expr::Slot>,

    pub(super) str_scratch: Vec<u8>,

    pub(super) call_ret_scratch: Vec<(u8, Value)>,

    pub(super) domain_args_scratch: Vec<crate::event::ArgValue>,

    pub(super) decode_cache: rustc_hash::FxHashMap<u64, Vec<DecodedWindow>>,
    pub(super) decode_cache_entries: usize,
    pub(super) texts: BTreeMap<String, Vec<u8>>,

    pub(super) text: crate::text::TextState,

    pub(super) text_layer_probe: Option<Box<dyn FnMut(&[u8]) -> Option<(i64, i64)>>>,

    pub(super) script_codec: yu_format::Codec,

    pub(super) sjis_lead_remap: Option<u16>,

    pub(super) name_codec: yu_format::Codec,

    pub(super) display: DisplayConfig,

    pub(crate) translation: Option<crate::translation::TranslationTable>,

    pub(super) menu_code: i64,

    pub(super) window_exec_max: i64,
    pub(super) window_exec_min: i64,
    pub(super) window_exec_close: i64,

    pub(super) window_exec_caption: i64,
    pub(super) executed: u64,

    pub(super) command_hits: CommandHits,
    pub(super) unfused: bool,

    pub(super) hit_mark: Vec<u64>,

    pub(super) prof_commands: bool,

    pub(super) prof_ns: Vec<u64>,

    pub(super) prof_calls: u64,
    pub(super) fused_commands: Option<usize>,
    pub(super) aot_stats: AotStats,
    pub(super) native_profile: Option<Box<NativeProfile>>,
    #[cfg(yu_aot)]
    pub(super) archive_compatible: std::cell::OnceCell<bool>,

    pub(super) prof_sample: u64,

    pub(super) prof_hits: Vec<u64>,

    pub(super) globals_restore: Vec<GlobalRestore>,

    pub(super) last_global_restore: Vec<Option<u64>>,

    pub(super) varact_calls: u64,
    pub(super) varact_init_calls: u64,
    pub(super) varact_type_calls: u64,
    pub(super) restore_skips: u64,
    pub(super) restore_rows: u64,

    pub(super) prof_varact_sites: BTreeMap<(u32, u32), u64>,

    pub(super) prof_sites: rustc_hash::FxHashMap<(u8, u32, u32), u64>,

    pub(super) varact_ops: [u64; 8],

    pub(super) varact_bytes: u64,

    pub(super) script_slot_hits: u64,

    pub(super) script_error_reported: bool,

    pub(super) dialogs: Vec<crate::dialog::DialogRequest>,
    pub(super) next_dialog_id: u64,

    pub(super) clipboard: Vec<u8>,

    pub(crate) other: Option<crate::other::State>,

    pub(super) drop_files: Vec<Vec<u8>>,

    pub(super) last_text_lines: usize,

    pub(super) command_enable: Vec<u8>,
    pub(super) unimplemented_cmds: BTreeMap<String, u64>,
    pub(super) unimplemented_reported: std::collections::BTreeSet<String>,

    pub(super) aligned_stub_reported: std::collections::BTreeSet<String>,

    pub(super) taskinfo_type_reported: std::collections::BTreeSet<String>,

    pub(super) window_payload_reported: std::collections::BTreeSet<(u32, u32, u16)>,

    pub(super) event_capacity: usize,

    pub(super) events_dropped: u64,

    pub(super) cur_script: u32,
    pub(super) cur_pc: u32,

    pub(crate) cur_task: String,

    pub(super) cur_task_seq: u64,

    pub(super) task_view: Vec<TaskView>,

    pub(super) asset_size_cache: FxHashMap<Vec<u8>, Option<(u32, u32)>>,

    pub(super) movie_meta_cache: FxHashMap<Vec<u8>, Option<crate::event::MovieInfo>>,

    pub(super) movie: MovieState,

    pub(super) movie_host: Option<Box<dyn crate::event::MovieHost>>,
}

impl Vm {
    pub fn input_settings(&self) -> &crate::input::InputSettings {
        self.input.settings()
    }
    pub(crate) fn emit(&mut self, ev: VmEvent) {
        let graphics_relevant = matches!(
            &ev,
            VmEvent::FrameStart { .. }
                | VmEvent::FrameEnd { .. }
                | VmEvent::Text { .. }
                | VmEvent::DomainCall {
                    domain: crate::event::Domain::Graphics
                        | crate::event::Domain::Window
                        | crate::event::Domain::Movie,
                    ..
                }
        );
        let mut consumed_by_host = false;
        if graphics_relevant {
            if let Some(host) = self.graphics_host.as_mut() {
                host.apply_event(&ev);

                consumed_by_host = true;
            }
        }

        if !self.record_events
            && consumed_by_host
            && matches!(
                &ev,
                VmEvent::DomainCall {
                    domain: crate::event::Domain::Graphics | crate::event::Domain::Window,
                    ..
                }
            )
        {
            return;
        }
        let sound_relevant = matches!(
            &ev,
            VmEvent::FrameStart { .. }
                | VmEvent::FrameEnd { .. }
                | VmEvent::DomainCall {
                    domain: crate::event::Domain::Sound,
                    ..
                }
        );
        if sound_relevant {
            if let Some(host) = self.sound_host.as_mut() {
                host.apply_event(&ev);
            }
        }

        let save_relevant = matches!(
            &ev,
            VmEvent::DomainCall {
                domain: crate::event::Domain::Save | crate::event::Domain::File,
                ..
            }
        );
        if save_relevant {
            if let Some(host) = self.save_host.as_mut() {
                host.apply_event(&ev);
            }
        }
        if self.events.len() >= self.event_capacity {
            let batch = (self.event_capacity / 4).max(1);
            let n = batch.min(self.events.len());
            self.events.drain(..n);
            self.events_dropped += n as u64;
        }
        self.events.push(ev);
    }
}

impl TaskExecutor for Vm {
    fn begin_logical_frame(&mut self, frame: u64) {
        self.frame = frame;
        let (x, y) = self.input.cursor();
        if let Some(host) = self.graphics_host.as_mut() {
            host.set_pointer(x, y);
        }
        self.emit(VmEvent::FrameStart { frame });
    }

    fn end_logical_frame(&mut self, frame: u64) {
        self.emit(VmEvent::FrameEnd { frame });
    }

    fn step_command(&mut self, task: &mut TaskNode) -> Result<StepOutcome, String> {
        self.step_burst(task, 1).1
    }

    fn step_burst(
        &mut self,
        task: &mut TaskNode,
        limit: usize,
    ) -> (usize, Result<StepOutcome, String>) {
        let cached = self.exec_slot.is_some() && self.exec_slot_seq == task.seq;
        if !cached {
            self.flush_exec_slot();
            let Some((id, st)) = self.exec.remove_entry(&task.id) else {
                return (1, Ok(StepOutcome::Finish));
            };
            self.exec_slot = Some((id, st));
            self.exec_slot_seq = task.seq;
        }

        if self.cur_task_seq != task.seq {
            self.cur_task_seq = task.seq;
            self.cur_task.clear();
            self.cur_task.push_str(&task.id);
        }

        let (id, mut st) = self.exec_slot.take().expect("just filled");
        let fast_mode =
            !self.unfused && !self.record_events && !self.prof_commands && self.other.is_none();
        self.fused_commands = (fast_mode && limit == usize::MAX).then_some(0);
        if let Some(profile) = self.native_profile.as_deref_mut() {
            profile.capped_bursts += u64::from(limit != usize::MAX);
            profile.slow_bursts += u64::from(!fast_mode);
        }
        let mut ran = 0usize;
        let mut last_site;

        let res = loop {
            #[cfg(yu_aot)]
            if self.fused_commands.is_some() {
                let blocks = self.run_native_chain(&mut st);
                ran += blocks;
                if blocks != 0 && !self.pending_effects.is_empty() {
                    last_site = (self.cur_script, self.cur_pc);
                    break Ok(StepOutcome::Continue);
                }
            }
            last_site = (st.script_id, st.pc);
            let step_res = if fast_mode {
                self.step_one_fast(&mut st, task)
            } else {
                self.step_one(&mut st, task)
            };
            match step_res {
                Ok(StepOutcome::Continue) => {
                    ran += 1;
                    if ran >= limit || !self.pending_effects.is_empty() {
                        break Ok(StepOutcome::Continue);
                    }
                }
                Ok(other) => {
                    ran += 1;
                    break Ok(other);
                }
                Err(e) => {
                    self.cur_script = last_site.0;
                    self.cur_pc = last_site.1;
                    let (VmError::Fatal(d) | VmError::Diag(d)) = &e;
                    let code = d.code.to_string();
                    let detail = d.detail.clone();
                    let recoverable = matches!(
                        d.severity,
                        yu_diag::Severity::Unimplemented | yu_diag::Severity::Recoverable
                    );
                    if matches!(d.severity, yu_diag::Severity::Unimplemented) {
                        let name = self
                            .current_cmd()
                            .map(|cmd| cmd.name.clone())
                            .unwrap_or_default();
                        self.note_unimplemented(&name);
                    }
                    let positioned = self.locate(d.clone());
                    self.events.push(VmEvent::Diag {
                        frame: self.frame,
                        code,
                        detail,
                    });
                    self.emit_diag(positioned);
                    if recoverable {
                        ran += 1;
                        if ran >= limit || !self.pending_effects.is_empty() {
                            break Ok(StepOutcome::Continue);
                        }
                    } else {
                        ran += 1;
                        break Err(e.to_string());
                    }
                }
            }
        };

        ran += self.fused_commands.take().unwrap_or(0);
        self.cur_script = last_site.0;
        self.cur_pc = last_site.1;
        task.pc = st.pc;
        task.script_id = st.script_id;

        match res {
            Ok(out) => {
                let finishing =
                    matches!(out, StepOutcome::Finish | StepOutcome::ExitProgram { .. });
                if !finishing {
                    self.exec_slot = Some((id, st));
                } else {
                    self.emit(VmEvent::TaskFinish {
                        frame: self.frame,
                        id: id.clone(),
                    });
                }
                (ran, Ok(out))
            }
            Err(msg) => {
                self.events.push(VmEvent::TaskFinish {
                    frame: self.frame,
                    id: id.clone(),
                });
                (ran, Err(msg))
            }
        }
    }

    fn drain_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.pending_effects)
    }

    fn task_removed(&mut self, id: &str) {
        let cached_hit = matches!(&self.exec_slot, Some((slot_id, _)) if slot_id == id);
        if cached_hit {
            self.exec_slot = None;
            self.exec_slot_seq = u64::MAX;
        }
        if cached_hit || self.exec.remove(id).is_some() {
            self.emit(VmEvent::TaskFinish {
                frame: self.frame,
                id: id.to_string(),
            });
        }
    }

    fn text_advance_requested(&self) -> bool {
        self.input
            .text_advance_requested(&self.text.click_buttons, &self.text.skip_buttons)
    }

    fn text_auto_mode(&self) -> bool {
        self.text.output_mode == 1
    }

    fn consume_text_clear_request(&mut self) {
        self.text.consume_clear_request();
    }

    fn text_reveal_complete(&self) -> bool {
        if let Some(v) = self.other_text_reveal_complete() {
            return v;
        }
        self.text.line_complete()
    }

    fn dialog_pending(&self, task: &str) -> bool {
        self.dialogs.iter().any(|d| d.task == task)
    }

    fn sync_task_view(&mut self, view: Vec<TaskView>) {
        self.task_view = view;
    }
}

impl Vm {}
