use yu_model::event::Domain;

use crate::vm::handlers::CHECK_NOOP_COMMANDS;
use crate::vm::handlers::DEFAULT_SLOT_COMMANDS;
use crate::vm::handlers::HandlerKind;
use crate::vm::handlers::NOOP_COMMANDS;

pub fn build_handler_table(yscm: &yu_model::tables::YscmTable) -> Vec<HandlerKind> {
    let mut table = Vec::with_capacity(yscm.len());
    for i in 0..yscm.len() {
        let name = yscm.command(i as u8).map_or("", |c| c.name.as_str());

        let kind = if DEFAULT_SLOT_COMMANDS.contains(&name) {
            HandlerKind::ScriptError
        } else if NOOP_COMMANDS.contains(&name) {
            HandlerKind::Noop
        } else if CHECK_NOOP_COMMANDS.contains(&name) {
            HandlerKind::NoopEval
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
                "MENUINFO" => HandlerKind::Menuinfo,
                "TEXT" => HandlerKind::Text,
                "_" => HandlerKind::TextOut,
                "WORD" => HandlerKind::Word,
                "RETURNCODE" => HandlerKind::ReturnCode,
                "TEXTINFO" => HandlerKind::Textinfo,
                "LABELINFO" => HandlerKind::Labelinfo,
                "DIALOG" => HandlerKind::Dialog,

                "TRAY" => HandlerKind::Domain(Domain::Window),
                "CLIPACT" => HandlerKind::Clipact,
                "CLIPINFO" => HandlerKind::Clipinfo,

                "CSV" => HandlerKind::Csv,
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

        table.push(kind);
    }
    table
}

fn domain_of(name: &str) -> Domain {
    if name.starts_with("CG") {
        Domain::Graphics
    } else if name.starts_with("SOUND") {
        Domain::Sound
    } else if name == "SAVE" || name == "LOAD" || name == "SAVEEND" {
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
