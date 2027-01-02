mod globals;

use std::collections::BTreeMap;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_model::code;
use yu_model::diag;
use yu_model::input::InputBinding;
use yu_model::input::InputState;
use yu_model::value::VariableStore;

use crate::task::MAIN_TASK_ID;
use crate::task::Scheduler;
use crate::task::TaskSeed;
use crate::vm::BootConfig;
use crate::vm::ExecState;
use crate::vm::MoviePlayerState;
use crate::vm::TableSet;
use crate::vm::Vm;
use crate::vm::clock::Clock;
use crate::vm::cursor::Cursor;
use crate::vm::decode::build_param_plans;
use crate::vm::decode_cache::DecodeCache;
use crate::vm::dialogs::Dialogs;
use crate::vm::env::Env;
use crate::vm::exec_frames::ExecFrames;
use crate::vm::hosts::Hosts;
use crate::vm::inputs::Inputs;
use crate::vm::media::Media;
use crate::vm::outbox::Outbox;
use crate::vm::plans::Plans;
use crate::vm::reports::Reports;
use crate::vm::scratch::Scratch;
use crate::vm::screens::Screens;
use crate::vm::script_text::ScriptText;
use crate::vm::settings::Settings;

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
        let mut tables = TableSet::load(src.as_ref(), cfg.script_key)?;
        let handler_of = crate::vm::handlers::build_handler_table(&tables.boot.yscm);
        let sysvar_kinds = crate::sysvar::build_kind_table(&tables.boot.sysvars);
        let param_plans = build_param_plans(&tables.boot.yscm);
        let param_names = tables
            .boot
            .yscm
            .commands
            .iter()
            .map(|cmd| cmd.params.iter().map(|p| p.name.clone()).collect::<Rc<[String]>>())
            .collect();

        let entry_name = match yu_format::codec::encode(&cfg.entry_label, b"entry") {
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

        let screen_label_map = crate::screen_state::build_screen_label_map(|name| {
            tables
                .boot
                .labels
                .get_bytes(name)
                .map(|l| (u32::from(l.script_id), l.pc))
        });
        let vertical_output_site = crate::vm::vertical_text::resolve_vertical_output_site(|name| {
            tables
                .boot
                .labels
                .get_bytes(name)
                .map(|l| (u32::from(l.script_id), l.pc))
        });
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

        let _handler_len = handler_of.len();

        let mut vm = Vm {
            decode_cache: DecodeCache {
                decode_cache: rustc_hash::FxHashMap::default(),

                decode_cache_entries: 0,
            },

            inputs: Inputs {
                input: InputState::new(),

                binding,
            },

            exec_frames: ExecFrames {
                exec: rustc_hash::FxHashMap::default(),

                exec_slot: None,

                exec_slot_seq: u64::MAX,
            },

            cursor: Cursor {
                cur_script: script_id,

                cur_pc: pc,

                cur_task: MAIN_TASK_ID.to_string(),

                cur_task_seq: u64::MAX,

                task_view: Vec::new(),
            },

            outbox: Outbox {
                diags: Vec::new(),

                pending_effects: Vec::new(),
            },

            reports: Reports {
                script_errors: Vec::new(),

                script_error_reported: false,

                unimplemented_reported: std::collections::BTreeSet::new(),

                aligned_stub_reported: std::collections::BTreeSet::new(),

                taskinfo_type_reported: std::collections::BTreeSet::new(),
            },

            dialogs: Dialogs {
                dialogs: Vec::new(),

                next_dialog_id: 1,

                clipboard: Vec::new(),
            },

            media: Media {
                asset_size_cache: FxHashMap::default(),

                movie_meta_cache: FxHashMap::default(),

                movie: MoviePlayerState::default(),
            },

            settings: Settings {
                background_exec: true,

                screensaver_allowed: true,

                window_exec_max: 0,

                window_exec_min: 0,

                window_exec_close: 0,

                window_exec_caption: 0,

                command_enable: vec![1u8; 128],
            },

            env: Env {
                argv: cfg.argv,

                paths: cfg.paths,

                save_root: cfg.save_root,

                system_root: cfg.system_root,

                window_init_pos: cfg.window_init_pos,

                save_path_type: cfg.save_path_type,

                disk_free_bytes: cfg.disk_free_bytes,

                sys_count,
            },

            screens: Screens {
                screen,

                screen_state: crate::screen_state::ScreenState::default(),

                screen_label_map,

                last_screen_site: None,

                menu_code: 0,
            },

            script_text: ScriptText {
                texts: BTreeMap::new(),

                text: yu_model::text::TextState::default(),

                text_layer_probe: None,

                tunnel: cfg.tunnel,

                translation: cfg.translation,

                vertical_output_site,

                vertical_text_active: None,

                text_total,
            },

            plans: Plans {
                handler_of,

                sysvar_kinds,

                param_plans,

                param_names,

                compiled: Vec::new(),

                label_cache: rustc_hash::FxHashMap::default(),

                fused_commands: None,

                #[cfg(yu_aot)]
                archive_compatible: Default::default(),
            },

            scratch: Scratch {
                eval_scratch: Vec::new(),

                str_scratch: Vec::new(),

                call_ret_scratch: Vec::new(),

                domain_args_scratch: Vec::new(),

                domain_args_small: smallvec::SmallVec::new(),

                cgact_id_scratch: Default::default(),
            },

            clock: Clock {
                frame: 0,

                now_ms: cfg.start_ms,

                live_clock: None,

                start_ms: cfg.start_ms,

                local_time: cfg.local_time,

                frame_ms: cfg.frame_ms,

                fps: cfg.fps,

                skip: false,

                fps_skip: false,
            },

            hosts: Hosts {
                graphics_host: None,

                sound_host: None,

                save_host: None,

                registry_host: None,

                movie_host: None,
            },
            src,
            aux,
            tables,
            scheduler: Scheduler::new(),
            store: VariableStore::new(),
            math3d_position_scale: cfg.math3d_position_scale,
            rng: crate::rng::Mt19937::new(cfg.rng_seed),
        };
        vm.apply_global_initial_values();
        vm.apply_script_locals(script_id);

        vm.exec_frames
            .exec
            .insert(MAIN_TASK_ID.to_string(), Box::new(ExecState::new(script_id, pc)));
        vm.scheduler.spawn(TaskSeed::main(script_id, pc));

        Ok(vm)
    }
}
