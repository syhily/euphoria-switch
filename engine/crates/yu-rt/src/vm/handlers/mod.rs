use yu_log::Boundary;

use crate::event::{ArgValue, Domain, JumpKind, VmEvent};
use crate::expr::LValue;
use crate::task::{Effect, StepOutcome, TaskSeed};
use crate::value::{ElemType, Value, VarRef, VarSpace};
use crate::vm::{
    Cmd, CmdWindow, ExecState, GosubFrame, IfFrame, LoopFrame, VaractPlan, Vm, VmError,
};
use crate::{code, diag, scriptpos};

pub(crate) const NEST_LIMIT: usize = 64;

pub(crate) const GOSUB_MAX_CALLS: usize = 64;

pub fn required_commands(yscm: &crate::tables::YscmTable) -> Result<(), yu_log::Diag> {
    const REQUIRED: &[&str] = &[
        "GOSUB", "RETURN", "GO", "IF", "ELSE", "IFBLEND", "IFEND", "LOOP", "LOOPEND", "WAIT",
        "LET", "INT", "FLT", "STR", "END",
    ];
    for name in REQUIRED {
        if yscm.index_of(name).is_none() {
            return Err(diag::fatal(
                code::table::INCOMPLETE,
                Boundary::Table,
                format!("ysc.ybn lacks the runtime-core required command `{name}` (incomplete project command table)"),
            )
            .at_table("ysc.ybn"));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlerKind {
    Gosub,
    Return,
    Go,
    If,
    Else,
    Ifblend,
    Ifend,
    Ifbreak,
    Ifcontinue,
    Loop,
    Loopend,
    Loopbreak,
    Loopcontinue,
    Wait,
    Fps,
    End,
    Let,
    Declare,
    Varinfo,
    Varact,
    Math,
    Task,
    Taskend,
    Taskinfo,
    Systeminfo,

    Fileinfo,

    Math3d,

    Cginfo,
    Fontinfo,
    Windowinfo,

    Movie,

    Movieend,

    Movieinfo,

    Ymvinfo,

    Ymv,
    Text,
    TextOut,
    Word,
    ReturnCode,
    Labelinfo,

    Textinfo,

    Dialog,

    Clipact,

    Clipinfo,

    ErrorTable,

    Reginfo,

    NoopEval,

    Csv,

    Csvinfo,

    Domain(Domain),

    Noop,

    ScriptError,

    Unknown,
}

const DEFAULT_SLOT_COMMANDS_0495: &[&str] = &[
    "F_FLT",
    "F_INT",
    "F_STR",
    "F_VAR",
    "G_FLT",
    "G_FLT2",
    "G_FLT3",
    "G_FLT4",
    "G_INT",
    "G_INT2",
    "G_INT3",
    "G_INT4",
    "G_STR",
    "G_STR2",
    "G_STR3",
    "G_STR4",
    "G_VAR",
    "MACRO",
    "S_VAR",
    "_IFDEF",
    "_IFNDEF",
    "_IFEND",
    ");",
    "SYSTEMMODE",
    "COMPILEMODE",
    "RELEASEMODE",
    "PROJECTFOLDER",
];

const NOOP_COMMANDS_0495: &[&str] = &[
    "DEBUGLIST",
    "LABEL",
    "PREP",
    "RETURNBREAK",
    "S_INT",
    "S_FLT",
    "S_STR",
    "SAVEINFO",
    "VAR",
];

const DEFAULT_SLOT_COMMANDS_0555: &[&str] = &[
    "F_FLT",
    "F_INT",
    "F_STR",
    "F_VAR",
    "G_FLT",
    "G_FLT2",
    "G_FLT3",
    "G_FLT4",
    "G_INT",
    "G_INT2",
    "G_INT3",
    "G_INT4",
    "G_STR",
    "G_STR2",
    "G_STR3",
    "G_STR4",
    "G_VAR",
    "MACRO",
    "S_VAR",
    "_IFDEF",
    "_IFNDEF",
    "_IFEND",
    "SYSTEMMODE",
    "COMPILEMODE",
    "RELEASEMODE",
    "PROJECTFOLDER",
];

const NOOP_COMMANDS_0555: &[&str] = &[
    "ALIAS",
    "DEBUGLIST",
    "PREP",
    "RETURNBREAK",
    "S_INT",
    "S_FLT",
    "S_STR",
];

const GUARD_NOOP_COMMANDS_0555: &[&str] = &["LABEL", "SAVEINFO", "VAR"];

pub fn build_handler_table(
    yscm: &crate::tables::YscmTable,
    semantics: &crate::semantics::SemanticProfile,
) -> Vec<HandlerKind> {
    let v555 = semantics.is_v555_family();
    let v500 = semantics.ysc_version == 500;
    let (default_slots, noop_slots) = if v555 {
        (DEFAULT_SLOT_COMMANDS_0555, NOOP_COMMANDS_0555)
    } else {
        (DEFAULT_SLOT_COMMANDS_0495, NOOP_COMMANDS_0495)
    };
    let mut table = Vec::with_capacity(yscm.len());
    for i in 0..yscm.len() {
        let name = yscm.command(i as u8).map(|c| c.name.as_str()).unwrap_or("");

        let mut kind = if default_slots.contains(&name) {
            HandlerKind::ScriptError
        } else if noop_slots.contains(&name) || (v555 && GUARD_NOOP_COMMANDS_0555.contains(&name)) {
            HandlerKind::Noop
        } else {
            match name {
                "GOSUB" => HandlerKind::Gosub,
                "RETURN" => HandlerKind::Return,
                "GO" => HandlerKind::Go,
                "IF" => HandlerKind::If,
                "ELSE" => HandlerKind::Else,
                "IFBLEND" => HandlerKind::Ifblend,
                "IFEND" => HandlerKind::Ifend,
                "IFBREAK" => HandlerKind::Ifbreak,
                "IFCONTINUE" => HandlerKind::Ifcontinue,
                "LOOP" => HandlerKind::Loop,
                "LOOPEND" => HandlerKind::Loopend,
                "LOOPBREAK" => HandlerKind::Loopbreak,
                "LOOPCONTINUE" => HandlerKind::Loopcontinue,
                "WAIT" => HandlerKind::Wait,
                "FPS" => HandlerKind::Fps,
                "END" => HandlerKind::End,
                "LET" => HandlerKind::Let,
                "INT" | "FLT" | "STR" => HandlerKind::Declare,
                "VARINFO" => HandlerKind::Varinfo,
                "VARACT" => HandlerKind::Varact,
                "MATH" => HandlerKind::Math,
                "TASK" => HandlerKind::Task,
                "TASKEND" => HandlerKind::Taskend,
                "TASKINFO" => HandlerKind::Taskinfo,
                "SYSTEMINFO" => HandlerKind::Systeminfo,
                "FILEINFO" => HandlerKind::Fileinfo,
                "MATH3D" => HandlerKind::Math3d,
                "CGINFO" => HandlerKind::Cginfo,
                "FONTINFO" => HandlerKind::Fontinfo,
                "WINDOWINFO" => HandlerKind::Windowinfo,
                "TEXT" => HandlerKind::Text,
                "_" => HandlerKind::TextOut,
                "WORD" => HandlerKind::Word,
                "RETURNCODE" => HandlerKind::ReturnCode,
                "TEXTINFO" => HandlerKind::Textinfo,
                "LABELINFO" => HandlerKind::Labelinfo,
                "DIALOG" => HandlerKind::Dialog,

                "TRAY" => HandlerKind::Domain(Domain::System),
                "CLIPACT" => HandlerKind::Clipact,
                "CLIPINFO" => HandlerKind::Clipinfo,

                "PLUG" | "ERRORINFO" => HandlerKind::NoopEval,

                "CSV" => {
                    let has_line = yscm
                        .command(i as u8)
                        .is_some_and(|c| c.params.iter().any(|p| p.name == "LINE"));
                    if v555 || has_line || i != 7 {
                        HandlerKind::Csv
                    } else {
                        HandlerKind::NoopEval
                    }
                }
                "CSVINFO" => HandlerKind::Csvinfo,
                "ERROR" => HandlerKind::ErrorTable,

                "REGINFO" => HandlerKind::Reginfo,

                "YMVINFO" => HandlerKind::Ymvinfo,

                "YMV" => HandlerKind::Ymv,
                "YMVEND" => HandlerKind::Domain(Domain::Movie),

                "MOVIE" => HandlerKind::Movie,
                "MOVIEEND" => HandlerKind::Movieend,
                "MOVIEINFO" => HandlerKind::Movieinfo,
                other => {
                    let domain = domain_of(other);
                    if domain != Domain::Other {
                        HandlerKind::Domain(domain)
                    } else {
                        HandlerKind::Unknown
                    }
                }
            }
        };

        if v500 && matches!(name, "MOVIE2" | "MOVIE2END" | "MOVIE2INFO" | "REGINFO") {
            kind = HandlerKind::NoopEval;
        }
        table.push(kind);
    }
    table
}

const IMAGE_HEADER_PROBE: usize = 4096;

mod control;
mod file_io;
pub(crate) mod helpers;
mod media_info;
mod system;
mod text;
mod variables;

use helpers::{compose_window_arg, domain_of};

pub(crate) use helpers::build_varact_plan;

impl Vm {
    pub(super) fn reference_slot_names(cmd: &str) -> Option<&'static str> {
        match cmd {
            "SAVE" => Some("SET"),
            "LOAD" | "FILEINFO" | "SOUNDINFO" => Some("LET"),
            _ => None,
        }
    }

    pub(super) fn eval_arg_windows(&mut self, st: &mut ExecState, cmd: &Cmd) -> Vec<ArgValue> {
        let mut args = Vec::with_capacity(cmd.windows.len());
        self.eval_arg_windows_into(st, cmd, &mut args);
        args
    }

    pub(super) fn eval_arg_windows_into(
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

    pub(super) fn domain_uses_generic_args(&self, kind: HandlerKind, cmd: &Cmd) -> bool {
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
    pub(in crate::vm) fn invoke_handler(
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
                             crates/yu-rt/docs/domain-event-contracts.md §9)",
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::YscmTable;
    use yu_format::yscm::{Arg, Command, CommandTable};

    fn synthetic(version: u32) -> YscmTable {
        let mut commands = Vec::with_capacity(121);
        for i in 0..121u8 {
            let name = match i {
                0 => "ALIAS".to_string(),
                7 => "CSV".to_string(),
                117 => "SYSTEMMODE".to_string(),
                _ => format!("X{i}"),
            };

            let args: Vec<Arg> = if i == 7 {
                vec![
                    Arg {
                        name: "FILE".into(),
                        flag: 1,
                        kind: 0,
                    },
                    Arg {
                        name: "LET".into(),
                        flag: 0,
                        kind: 0,
                    },
                ]
            } else {
                Vec::new()
            };
            commands.push(Command {
                name: name.into(),
                argc: args.len() as u8,
                args,
            });
        }
        YscmTable::from_format(CommandTable {
            version,
            commands,
            messages: vec![Vec::new(); 37],
            key_table: Box::new([0u8; 256]),
        })
        .expect("synthetic yscm")
    }

    #[test]
    fn v555_routes_alias_and_csv_from_555_dispatch_table() {
        let t = build_handler_table(
            &synthetic(555),
            &crate::semantics::SemanticProfile::from_yscm_version(555),
        );
        assert_eq!(t[0], HandlerKind::Noop, "v555 ALIAS = 0x423168 no-op");
        assert_eq!(t[7], HandlerKind::Csv, "v555 CSV = a real parser");
        assert_eq!(
            t[117],
            HandlerKind::ScriptError,
            "v555 SYSTEMMODE is still the default error slot"
        );
    }

    #[test]
    fn legacy_routes_keep_0495_stub_semantics() {
        let t = build_handler_table(
            &synthetic(495),
            &crate::semantics::SemanticProfile::from_yscm_version(495),
        );
        assert_eq!(t[0], HandlerKind::Unknown, "the 0.495 table has no ALIAS");
        assert_eq!(t[7], HandlerKind::NoopEval, "0.495 CSV is an empty stub");
    }
}
