use yu_model::event::Domain;

use crate::vm::handlers::DEFAULT_SLOT_COMMANDS_0495;
use crate::vm::handlers::DEFAULT_SLOT_COMMANDS_0555;
use crate::vm::handlers::GUARD_NOOP_COMMANDS_0555;
use crate::vm::handlers::HandlerKind;
use crate::vm::handlers::NOOP_COMMANDS_0495;
use crate::vm::handlers::NOOP_COMMANDS_0555;

pub fn build_handler_table(
    yscm: &yu_model::tables::YscmTable,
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

fn domain_of(name: &str) -> Domain {
    if name.starts_with("CG") {
        Domain::Graphics
    } else if name.starts_with("SOUND") || name == "CDDA" || name == "MIDI" || name == "MIDIEND" || name == "MIDIINFO" {
        Domain::Sound
    } else if name == "SAVE" || name == "LOAD" || name.starts_with("SAVEINFO") || name == "SAVEEND" {
        Domain::Save
    } else if name.starts_with("FILE") {
        Domain::File
    } else if name.starts_with("MENU") {
        Domain::Menu
    } else if name.starts_with("WINDOW") {
        Domain::Window
    } else if name.starts_with("MOVIE") {
        Domain::Movie
    } else if name.starts_with("FLASH") {
        Domain::Flash
    } else if name.starts_with("EMOTE") {
        Domain::Emote
    } else if name.starts_with("SYSTEM") || name == "INPUT" || name == "MOUSE" {
        Domain::System
    } else if name.starts_with("FONT") {
        Domain::Graphics
    } else {
        Domain::Other
    }
}
