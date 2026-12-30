use yu_model::sysvar_abi::SysVarTable;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SysvarKind {
    Lc,

    PInt,
    PFlt,
    PStr,
    PFlg,

    RInt,
    RFlt,
    RStr,
    RFlg,

    TInt,
    TFlt,
    TStr,

    Chr,
    Undoc,
    Time,
    OsTime,
    Pai,
    Debugmode,
    SystemVersion,
    ScreenSizeX,
    ScreenSizeY,
    MediaReadonly,
    OsSound,
    ScreenColor,
    Dxmode,
    Argc,
    Argv,
    Path,
    PadNumber,
    Button,
    NumCount,
    Inp,
    Keylast,
    Mouselast,
    Code,

    Text,
    TextFlag,
    TextNum,
    Menucode,
    WindowExec,
    WindowInitPos,
    SavePathType,
    Ret,
}

pub(crate) fn build_kind_table(sysvars: &SysVarTable) -> Vec<SysvarKind> {
    sysvars.decls.iter().map(|decl| kind_of(&decl.name)).collect()
}

pub(crate) fn kind_of(name: &str) -> SysvarKind {
    match name {
        "_LC" => SysvarKind::Lc,
        "_PINT" => SysvarKind::PInt,
        "_PFLT" => SysvarKind::PFlt,
        "_PSTR" => SysvarKind::PStr,
        "_PFLG" => SysvarKind::PFlg,
        "_RINT" => SysvarKind::RInt,
        "_RFLT" => SysvarKind::RFlt,
        "_RSTR" => SysvarKind::RStr,
        "_RFLG" => SysvarKind::RFlg,
        "_TINT" => SysvarKind::TInt,
        "_TFLT" => SysvarKind::TFlt,
        "_TSTR" => SysvarKind::TStr,
        "_CHR" => SysvarKind::Chr,
        "_SYSTEM_FRAME" | "_SYSTEM_TASKFRAME" | "_SYSTEM_TIME" => SysvarKind::Undoc,
        "_TIME" => SysvarKind::Time,
        "_OS_TIME" => SysvarKind::OsTime,
        "_PAI" => SysvarKind::Pai,
        "_DEBUGMODE" => SysvarKind::Debugmode,
        "_SYSTEM_VERSION" => SysvarKind::SystemVersion,
        "_SCREEN_SIZE_X" => SysvarKind::ScreenSizeX,
        "_SCREEN_SIZE_Y" => SysvarKind::ScreenSizeY,
        "_MEDIA_READONLY" => SysvarKind::MediaReadonly,
        "_OS_SOUND" => SysvarKind::OsSound,
        "_SCREEN_COLOR" => SysvarKind::ScreenColor,
        "_DXMODE" => SysvarKind::Dxmode,
        "_ARGC" => SysvarKind::Argc,
        "_ARGV" => SysvarKind::Argv,
        "_SYSTEM_PATH" | "_SAVE_PATH" | "_APPDATA_PATH" | "_PERSONAL_PATH" | "_PROJECT_PATH" => SysvarKind::Path,
        "_PAD_NUMBER" => SysvarKind::PadNumber,
        _ if name.starts_with("_KEY_")
            || name.starts_with("_MOUSE_")
            || name.starts_with("_PAD_")
            || name.starts_with("_PADNUM_") =>
        {
            SysvarKind::Button
        }
        _ if name.starts_with("_KEYNUM_") || name.starts_with("_MOUSENUM_") => SysvarKind::NumCount,
        "_INP" => SysvarKind::Inp,
        "_KEYLAST" => SysvarKind::Keylast,
        "_MOUSELAST" => SysvarKind::Mouselast,
        _ if name.starts_with("_CODE_") => SysvarKind::Code,
        "_TEXT" => SysvarKind::Text,
        "_TEXT_FLAG" => SysvarKind::TextFlag,
        "_TEXT_NUM" => SysvarKind::TextNum,
        "_MENUCODE" => SysvarKind::Menucode,
        "_WINDOW_EXEC_MAX" | "_WINDOW_EXEC_MIN" | "_WINDOW_EXEC_CLOSE" | "_WINDOW_EXEC_CAPTION" => {
            SysvarKind::WindowExec
        }
        "_WINDOW_INIT_POS" => SysvarKind::WindowInitPos,
        "_SAVE_PATH_TYPE" => SysvarKind::SavePathType,
        "_RET" => SysvarKind::Ret,
        _ => SysvarKind::Undoc,
    }
}
