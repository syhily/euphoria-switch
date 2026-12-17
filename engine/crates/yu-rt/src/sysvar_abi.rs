use yu_log::Boundary;

use crate::tables::VarImage;
use crate::{code, diag};

pub const ABI_VERSION: u32 = 474;
pub const ABI_NAME: &str = "sysvar-abi-0474";
pub const ABI_SOURCE_YCD_SHA256: &str =
    "ba66d7ecd298782710ab45b00cdd10d3ae6b3c2ac3ad8b0661dfb6ad6f520e96";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SysVarDecl {
    pub name: String,
    pub value_type: u8,
    pub dims: Vec<u32>,
}

static DECLS_0474: &[(&str, u8, &[u32])] = &[
    ("_TIME", 1, &[2, 8]),
    ("_OS_TIME", 1, &[5]),
    ("_OS_VERSION", 1, &[]),
    ("_OS_DXVERSION", 1, &[]),
    ("_OS_SOUND", 1, &[]),
    ("_OS_MEMTOTAL", 1, &[]),
    ("_OS_MEMUSE", 1, &[]),
    ("_OS_MEMAVAIL", 1, &[]),
    ("_MEDIA_TYPE", 1, &[]),
    ("_MEDIA_READONLY", 1, &[]),
    ("_PAI", 2, &[]),
    ("_DEBUGMODE", 1, &[]),
    ("_ARGV", 3, &[9]),
    ("_ARGC", 1, &[]),
    ("_DROPFILE", 3, &[1024]),
    ("_DROPFILE_NUM", 1, &[]),
    ("_SERIAL_GNO", 1, &[]),
    ("_SERIAL_GNO2", 1, &[]),
    ("_SERIAL_GNO3", 1, &[]),
    ("_SERIAL_GNO4", 1, &[]),
    ("_SERIAL_GNO5", 1, &[]),
    ("_SERIAL_GNO6", 1, &[]),
    ("_SERIAL_GNO7", 1, &[]),
    ("_SERIAL_GNO8", 1, &[]),
    ("_SERIAL_LNO", 1, &[]),
    ("_SERIAL_LNO2", 1, &[]),
    ("_SERIAL_LNO3", 1, &[]),
    ("_SERIAL_LNO4", 1, &[]),
    ("_SERIAL_LNO5", 1, &[]),
    ("_SERIAL_LNO6", 1, &[]),
    ("_SERIAL_LNO7", 1, &[]),
    ("_SERIAL_LNO8", 1, &[]),
    ("_SERIAL_GNO", 3, &[]),
    ("_SERIAL_GNO2", 3, &[]),
    ("_SERIAL_GNO3", 3, &[]),
    ("_SERIAL_GNO4", 3, &[]),
    ("_SERIAL_GNO5", 3, &[]),
    ("_SERIAL_GNO6", 3, &[]),
    ("_SERIAL_GNO7", 3, &[]),
    ("_SERIAL_GNO8", 3, &[]),
    ("_SERIAL_LNO", 3, &[]),
    ("_SERIAL_LNO2", 3, &[]),
    ("_SERIAL_LNO3", 3, &[]),
    ("_SERIAL_LNO4", 3, &[]),
    ("_SERIAL_LNO5", 3, &[]),
    ("_SERIAL_LNO6", 3, &[]),
    ("_SERIAL_LNO7", 3, &[]),
    ("_SERIAL_LNO8", 3, &[]),
    ("_LC", 1, &[]),
    ("_RET", 1, &[]),
    ("_PINT", 1, &[11]),
    ("_PFLT", 2, &[11]),
    ("_PSTR", 3, &[11]),
    ("_PFLG", 1, &[11]),
    ("_RINT", 1, &[11]),
    ("_RFLT", 2, &[11]),
    ("_RSTR", 3, &[11]),
    ("_RFLG", 1, &[11]),
    ("_TINT", 1, &[11]),
    ("_TFLT", 1, &[11]),
    ("_TSTR", 1, &[11]),
    ("_;M", 3, &[]),
    ("_;M2", 3, &[]),
    ("_;M3", 3, &[]),
    ("_;M4", 3, &[]),
    ("_;M5", 3, &[]),
    ("_;M6", 3, &[]),
    ("_;M7", 3, &[]),
    ("_;M8", 3, &[]),
    ("_;M9", 3, &[]),
    ("_;M10", 3, &[]),
    ("_;MB", 3, &[]),
    ("_;MB2", 3, &[]),
    ("_;MB3", 3, &[]),
    ("_;MB4", 3, &[]),
    ("_;MB5", 3, &[]),
    ("_;MB6", 3, &[]),
    ("_;MB7", 3, &[]),
    ("_;MB8", 3, &[]),
    ("_;MB9", 3, &[]),
    ("_;MB10", 3, &[]),
    ("_SYSTEM_PATH", 3, &[]),
    ("_PROJECT_PATH", 3, &[]),
    ("_SAVE_PATH", 3, &[]),
    ("_APPDATA_PATH", 3, &[]),
    ("_PERSONAL_PATH", 3, &[]),
    ("_SYSTEM_VERSION", 1, &[]),
    ("_SYSTEM_FRAME", 1, &[]),
    ("_SYSTEM_TASKFRAME", 1, &[]),
    ("_SYSTEM_TIME", 1, &[]),
    ("_SAVE_PATH_TYPE", 1, &[]),
    ("_DXMODE", 1, &[]),
    ("_SCREEN_COLOR", 1, &[]),
    ("_SCREEN_SIZE_X", 1, &[]),
    ("_SCREEN_SIZE_Y", 1, &[]),
    ("_WINDOW_EXEC_MAX", 1, &[]),
    ("_WINDOW_EXEC_MIN", 1, &[]),
    ("_WINDOW_EXEC_CLOSE", 1, &[]),
    ("_WINDOW_EXEC_CAPTION", 1, &[]),
    ("_WINDOW_INIT_POS", 1, &[]),
    ("_TEXT", 3, &[]),
    ("_TEXT_FLAG", 3, &[]),
    ("_TEXT_NUM", 1, &[]),
    ("_TASK", 3, &[]),
    ("_TASK_NUM", 1, &[]),
    ("_CHR", 3, &[256]),
    ("_CGSET", 3, &[]),
    ("_SOUNDSET", 3, &[]),
    ("_TASKSET", 3, &[]),
    ("_MENUSET", 3, &[]),
    ("_MENUCODE", 1, &[]),
    ("_MOUSE_X", 1, &[]),
    ("_MOUSE_X0", 1, &[]),
    ("_MOUSE_X1", 1, &[]),
    ("_MOUSE_X2", 1, &[]),
    ("_MOUSE_X3", 1, &[]),
    ("_MOUSE_Y", 1, &[]),
    ("_MOUSE_Y0", 1, &[]),
    ("_MOUSE_Y1", 1, &[]),
    ("_MOUSE_Y2", 1, &[]),
    ("_MOUSE_Y3", 1, &[]),
    ("_PAD_NUMBER", 1, &[]),
    ("_INP", 1, &[1024]),
    ("_KEYLAST", 1, &[]),
    ("_MOUSELAST", 1, &[]),
    ("_MOUSE_L", 1, &[]),
    ("_MOUSE_L1", 1, &[]),
    ("_MOUSE_L2", 1, &[]),
    ("_MOUSE_L3", 1, &[]),
    ("_MOUSE_R", 1, &[]),
    ("_MOUSE_R1", 1, &[]),
    ("_MOUSE_R2", 1, &[]),
    ("_MOUSE_R3", 1, &[]),
    ("_MOUSE_M", 1, &[]),
    ("_MOUSE_M1", 1, &[]),
    ("_MOUSE_M2", 1, &[]),
    ("_MOUSE_M3", 1, &[]),
    ("_MOUSE_U", 1, &[]),
    ("_MOUSE_U1", 1, &[]),
    ("_MOUSE_U2", 1, &[]),
    ("_MOUSE_U3", 1, &[]),
    ("_MOUSE_D", 1, &[]),
    ("_MOUSE_D1", 1, &[]),
    ("_MOUSE_D2", 1, &[]),
    ("_MOUSE_D3", 1, &[]),
    ("_KEY_A", 1, &[]),
    ("_KEY_B", 1, &[]),
    ("_KEY_C", 1, &[]),
    ("_KEY_D", 1, &[]),
    ("_KEY_E", 1, &[]),
    ("_KEY_F", 1, &[]),
    ("_KEY_G", 1, &[]),
    ("_KEY_H", 1, &[]),
    ("_KEY_I", 1, &[]),
    ("_KEY_J", 1, &[]),
    ("_KEY_K", 1, &[]),
    ("_KEY_L", 1, &[]),
    ("_KEY_M", 1, &[]),
    ("_KEY_N", 1, &[]),
    ("_KEY_O", 1, &[]),
    ("_KEY_P", 1, &[]),
    ("_KEY_Q", 1, &[]),
    ("_KEY_R", 1, &[]),
    ("_KEY_S", 1, &[]),
    ("_KEY_T", 1, &[]),
    ("_KEY_U", 1, &[]),
    ("_KEY_V", 1, &[]),
    ("_KEY_W", 1, &[]),
    ("_KEY_X", 1, &[]),
    ("_KEY_Y", 1, &[]),
    ("_KEY_Z", 1, &[]),
    ("_KEY_0", 1, &[]),
    ("_KEY_1", 1, &[]),
    ("_KEY_2", 1, &[]),
    ("_KEY_3", 1, &[]),
    ("_KEY_4", 1, &[]),
    ("_KEY_5", 1, &[]),
    ("_KEY_6", 1, &[]),
    ("_KEY_7", 1, &[]),
    ("_KEY_8", 1, &[]),
    ("_KEY_9", 1, &[]),
    ("_KEY_F1", 1, &[]),
    ("_KEY_F2", 1, &[]),
    ("_KEY_F3", 1, &[]),
    ("_KEY_F4", 1, &[]),
    ("_KEY_F5", 1, &[]),
    ("_KEY_F6", 1, &[]),
    ("_KEY_F7", 1, &[]),
    ("_KEY_F8", 1, &[]),
    ("_KEY_F9", 1, &[]),
    ("_KEY_F10", 1, &[]),
    ("_KEY_F11", 1, &[]),
    ("_KEY_F12", 1, &[]),
    ("_KEY_F13", 1, &[]),
    ("_KEY_F14", 1, &[]),
    ("_KEY_F15", 1, &[]),
    ("_KEY_F16", 1, &[]),
    ("_KEY_F17", 1, &[]),
    ("_KEY_F18", 1, &[]),
    ("_KEY_F19", 1, &[]),
    ("_KEY_F20", 1, &[]),
    ("_KEY_F21", 1, &[]),
    ("_KEY_F22", 1, &[]),
    ("_KEY_F23", 1, &[]),
    ("_KEY_F24", 1, &[]),
    ("_KEY_NUM0", 1, &[]),
    ("_KEY_NUM1", 1, &[]),
    ("_KEY_NUM2", 1, &[]),
    ("_KEY_NUM3", 1, &[]),
    ("_KEY_NUM4", 1, &[]),
    ("_KEY_NUM5", 1, &[]),
    ("_KEY_NUM6", 1, &[]),
    ("_KEY_NUM7", 1, &[]),
    ("_KEY_NUM8", 1, &[]),
    ("_KEY_NUM9", 1, &[]),
    ("_KEY_NUMADD", 1, &[]),
    ("_KEY_NUMSUB", 1, &[]),
    ("_KEY_NUMMUL", 1, &[]),
    ("_KEY_NUMDIV", 1, &[]),
    ("_KEY_NUMDEC", 1, &[]),
    ("_KEY_BS", 1, &[]),
    ("_KEY_TAB", 1, &[]),
    ("_KEY_ENTER", 1, &[]),
    ("_KEY_SPACE", 1, &[]),
    ("_KEY_SHIFT", 1, &[]),
    ("_KEY_CTRL", 1, &[]),
    ("_KEY_ALT", 1, &[]),
    ("_KEY_LEFT", 1, &[]),
    ("_KEY_RIGHT", 1, &[]),
    ("_KEY_UP", 1, &[]),
    ("_KEY_DOWN", 1, &[]),
    ("_KEY_INSERT", 1, &[]),
    ("_KEY_DELETE", 1, &[]),
    ("_KEY_HELP", 1, &[]),
    ("_KEY_SCROLL", 1, &[]),
    ("_KEY_NUMLOCK", 1, &[]),
    ("_KEY_ESC", 1, &[]),
    ("_KEY_PAGEUP", 1, &[]),
    ("_KEY_PAGEDOWN", 1, &[]),
    ("_KEY_HYPHEN", 1, &[]),
    ("_KEY_HOME", 1, &[]),
    ("_KEY_END", 1, &[]),
    ("_KEY_CIRCUMFLEX", 1, &[]),
    ("_KEY_YEN", 1, &[]),
    ("_KEY_AT", 1, &[]),
    ("_KEY_LEFTBRACKET", 1, &[]),
    ("_KEY_SEMICOLON", 1, &[]),
    ("_KEY_COLON", 1, &[]),
    ("_KEY_RIGHTBRACKET", 1, &[]),
    ("_KEY_COMMA", 1, &[]),
    ("_KEY_PERIOD", 1, &[]),
    ("_KEY_SLASH", 1, &[]),
    ("_KEY_BACKSLASH", 1, &[]),
    ("_KEY_ANY", 1, &[]),
    ("_PAD_UP", 1, &[16]),
    ("_PAD_DOWN", 1, &[16]),
    ("_PAD_LEFT", 1, &[16]),
    ("_PAD_RIGHT", 1, &[16]),
    ("_PAD_BUTTON", 1, &[16, 32]),
    ("_MOUSENUM_L", 1, &[]),
    ("_MOUSENUM_L1", 1, &[]),
    ("_MOUSENUM_L2", 1, &[]),
    ("_MOUSENUM_L3", 1, &[]),
    ("_MOUSENUM_R", 1, &[]),
    ("_MOUSENUM_R1", 1, &[]),
    ("_MOUSENUM_R2", 1, &[]),
    ("_MOUSENUM_R3", 1, &[]),
    ("_MOUSENUM_M", 1, &[]),
    ("_MOUSENUM_M1", 1, &[]),
    ("_MOUSENUM_M2", 1, &[]),
    ("_MOUSENUM_M3", 1, &[]),
    ("_MOUSENUM_U", 1, &[]),
    ("_MOUSENUM_U1", 1, &[]),
    ("_MOUSENUM_U2", 1, &[]),
    ("_MOUSENUM_U3", 1, &[]),
    ("_MOUSENUM_D", 1, &[]),
    ("_MOUSENUM_D1", 1, &[]),
    ("_MOUSENUM_D2", 1, &[]),
    ("_MOUSENUM_D3", 1, &[]),
    ("_KEYNUM_A", 1, &[]),
    ("_KEYNUM_B", 1, &[]),
    ("_KEYNUM_C", 1, &[]),
    ("_KEYNUM_D", 1, &[]),
    ("_KEYNUM_E", 1, &[]),
    ("_KEYNUM_F", 1, &[]),
    ("_KEYNUM_G", 1, &[]),
    ("_KEYNUM_H", 1, &[]),
    ("_KEYNUM_I", 1, &[]),
    ("_KEYNUM_J", 1, &[]),
    ("_KEYNUM_K", 1, &[]),
    ("_KEYNUM_L", 1, &[]),
    ("_KEYNUM_M", 1, &[]),
    ("_KEYNUM_N", 1, &[]),
    ("_KEYNUM_O", 1, &[]),
    ("_KEYNUM_P", 1, &[]),
    ("_KEYNUM_Q", 1, &[]),
    ("_KEYNUM_R", 1, &[]),
    ("_KEYNUM_S", 1, &[]),
    ("_KEYNUM_T", 1, &[]),
    ("_KEYNUM_U", 1, &[]),
    ("_KEYNUM_V", 1, &[]),
    ("_KEYNUM_W", 1, &[]),
    ("_KEYNUM_X", 1, &[]),
    ("_KEYNUM_Y", 1, &[]),
    ("_KEYNUM_Z", 1, &[]),
    ("_KEYNUM_0", 1, &[]),
    ("_KEYNUM_1", 1, &[]),
    ("_KEYNUM_2", 1, &[]),
    ("_KEYNUM_3", 1, &[]),
    ("_KEYNUM_4", 1, &[]),
    ("_KEYNUM_5", 1, &[]),
    ("_KEYNUM_6", 1, &[]),
    ("_KEYNUM_7", 1, &[]),
    ("_KEYNUM_8", 1, &[]),
    ("_KEYNUM_9", 1, &[]),
    ("_KEYNUM_F1", 1, &[]),
    ("_KEYNUM_F2", 1, &[]),
    ("_KEYNUM_F3", 1, &[]),
    ("_KEYNUM_F4", 1, &[]),
    ("_KEYNUM_F5", 1, &[]),
    ("_KEYNUM_F6", 1, &[]),
    ("_KEYNUM_F7", 1, &[]),
    ("_KEYNUM_F8", 1, &[]),
    ("_KEYNUM_F9", 1, &[]),
    ("_KEYNUM_F10", 1, &[]),
    ("_KEYNUM_F11", 1, &[]),
    ("_KEYNUM_F12", 1, &[]),
    ("_KEYNUM_F13", 1, &[]),
    ("_KEYNUM_F14", 1, &[]),
    ("_KEYNUM_F15", 1, &[]),
    ("_KEYNUM_F16", 1, &[]),
    ("_KEYNUM_F17", 1, &[]),
    ("_KEYNUM_F18", 1, &[]),
    ("_KEYNUM_F19", 1, &[]),
    ("_KEYNUM_F20", 1, &[]),
    ("_KEYNUM_F21", 1, &[]),
    ("_KEYNUM_F22", 1, &[]),
    ("_KEYNUM_F23", 1, &[]),
    ("_KEYNUM_F24", 1, &[]),
    ("_KEYNUM_NUM0", 1, &[]),
    ("_KEYNUM_NUM1", 1, &[]),
    ("_KEYNUM_NUM2", 1, &[]),
    ("_KEYNUM_NUM3", 1, &[]),
    ("_KEYNUM_NUM4", 1, &[]),
    ("_KEYNUM_NUM5", 1, &[]),
    ("_KEYNUM_NUM6", 1, &[]),
    ("_KEYNUM_NUM7", 1, &[]),
    ("_KEYNUM_NUM8", 1, &[]),
    ("_KEYNUM_NUM9", 1, &[]),
    ("_KEYNUM_NUMADD", 1, &[]),
    ("_KEYNUM_NUMSUB", 1, &[]),
    ("_KEYNUM_NUMMUL", 1, &[]),
    ("_KEYNUM_NUMDIV", 1, &[]),
    ("_KEYNUM_NUMDEC", 1, &[]),
    ("_KEYNUM_BACK", 1, &[]),
    ("_KEYNUM_TAB", 1, &[]),
    ("_KEYNUM_ENTER", 1, &[]),
    ("_KEYNUM_SPACE", 1, &[]),
    ("_KEYNUM_SHIFT", 1, &[]),
    ("_KEYNUM_CONTROL", 1, &[]),
    ("_KEYNUM_ALT", 1, &[]),
    ("_KEYNUM_LEFT", 1, &[]),
    ("_KEYNUM_RIGHT", 1, &[]),
    ("_KEYNUM_UP", 1, &[]),
    ("_KEYNUM_DOWN", 1, &[]),
    ("_KEYNUM_INSERT", 1, &[]),
    ("_KEYNUM_DELETE", 1, &[]),
    ("_KEYNUM_HELP", 1, &[]),
    ("_KEYNUM_SCROLL", 1, &[]),
    ("_KEYNUM_NUMLOCK", 1, &[]),
    ("_KEYNUM_ESCAPE", 1, &[]),
    ("_KEYNUM_PAGEUP", 1, &[]),
    ("_KEYNUM_PAGEDOWN", 1, &[]),
    ("_KEYNUM_HOME", 1, &[]),
    ("_KEYNUM_END", 1, &[]),
    ("_KEYNUM_HYPHEN", 1, &[]),
    ("_KEYNUM_CIRCUMFLEX", 1, &[]),
    ("_KEYNUM_YEN", 1, &[]),
    ("_KEYNUM_AT", 1, &[]),
    ("_KEYNUM_LEFTBRACKET", 1, &[]),
    ("_KEYNUM_SEMICOLON", 1, &[]),
    ("_KEYNUM_COLON", 1, &[]),
    ("_KEYNUM_RIGHTBRACKET", 1, &[]),
    ("_KEYNUM_COMMA", 1, &[]),
    ("_KEYNUM_PERIOD", 1, &[]),
    ("_KEYNUM_SLASH", 1, &[]),
    ("_KEYNUM_BACKSLASH", 1, &[]),
    ("_KEYNUM_ANY", 1, &[]),
    ("_PADNUM_UP", 1, &[16]),
    ("_PADNUM_DOWN", 1, &[16]),
    ("_PADNUM_LEFT", 1, &[16]),
    ("_PADNUM_RIGHT", 1, &[16]),
    ("_PADNUM_BUTTON", 1, &[16, 32]),
    ("_CODE_MOUSE_L", 1, &[]),
    ("_CODE_MOUSE_L1", 1, &[]),
    ("_CODE_MOUSE_L2", 1, &[]),
    ("_CODE_MOUSE_L3", 1, &[]),
    ("_CODE_MOUSE_R", 1, &[]),
    ("_CODE_MOUSE_R1", 1, &[]),
    ("_CODE_MOUSE_R2", 1, &[]),
    ("_CODE_MOUSE_R3", 1, &[]),
    ("_CODE_MOUSE_M", 1, &[]),
    ("_CODE_MOUSE_M1", 1, &[]),
    ("_CODE_MOUSE_M2", 1, &[]),
    ("_CODE_MOUSE_M3", 1, &[]),
    ("_CODE_MOUSE_U", 1, &[]),
    ("_CODE_MOUSE_U1", 1, &[]),
    ("_CODE_MOUSE_U2", 1, &[]),
    ("_CODE_MOUSE_U3", 1, &[]),
    ("_CODE_MOUSE_D", 1, &[]),
    ("_CODE_MOUSE_D1", 1, &[]),
    ("_CODE_MOUSE_D2", 1, &[]),
    ("_CODE_MOUSE_D3", 1, &[]),
    ("_CODE_A", 1, &[]),
    ("_CODE_B", 1, &[]),
    ("_CODE_C", 1, &[]),
    ("_CODE_D", 1, &[]),
    ("_CODE_E", 1, &[]),
    ("_CODE_F", 1, &[]),
    ("_CODE_G", 1, &[]),
    ("_CODE_H", 1, &[]),
    ("_CODE_I", 1, &[]),
    ("_CODE_J", 1, &[]),
    ("_CODE_K", 1, &[]),
    ("_CODE_L", 1, &[]),
    ("_CODE_M", 1, &[]),
    ("_CODE_N", 1, &[]),
    ("_CODE_O", 1, &[]),
    ("_CODE_P", 1, &[]),
    ("_CODE_Q", 1, &[]),
    ("_CODE_R", 1, &[]),
    ("_CODE_S", 1, &[]),
    ("_CODE_T", 1, &[]),
    ("_CODE_U", 1, &[]),
    ("_CODE_V", 1, &[]),
    ("_CODE_W", 1, &[]),
    ("_CODE_X", 1, &[]),
    ("_CODE_Y", 1, &[]),
    ("_CODE_Z", 1, &[]),
    ("_CODE_0", 1, &[]),
    ("_CODE_1", 1, &[]),
    ("_CODE_2", 1, &[]),
    ("_CODE_3", 1, &[]),
    ("_CODE_4", 1, &[]),
    ("_CODE_5", 1, &[]),
    ("_CODE_6", 1, &[]),
    ("_CODE_7", 1, &[]),
    ("_CODE_8", 1, &[]),
    ("_CODE_9", 1, &[]),
    ("_CODE_F1", 1, &[]),
    ("_CODE_F2", 1, &[]),
    ("_CODE_F3", 1, &[]),
    ("_CODE_F4", 1, &[]),
    ("_CODE_F5", 1, &[]),
    ("_CODE_F6", 1, &[]),
    ("_CODE_F7", 1, &[]),
    ("_CODE_F8", 1, &[]),
    ("_CODE_F9", 1, &[]),
    ("_CODE_F10", 1, &[]),
    ("_CODE_F11", 1, &[]),
    ("_CODE_F12", 1, &[]),
    ("_CODE_F13", 1, &[]),
    ("_CODE_F14", 1, &[]),
    ("_CODE_F15", 1, &[]),
    ("_CODE_F16", 1, &[]),
    ("_CODE_F17", 1, &[]),
    ("_CODE_F18", 1, &[]),
    ("_CODE_F19", 1, &[]),
    ("_CODE_F20", 1, &[]),
    ("_CODE_F21", 1, &[]),
    ("_CODE_F22", 1, &[]),
    ("_CODE_F23", 1, &[]),
    ("_CODE_F24", 1, &[]),
    ("_CODE_NUM0", 1, &[]),
    ("_CODE_NUM1", 1, &[]),
    ("_CODE_NUM2", 1, &[]),
    ("_CODE_NUM3", 1, &[]),
    ("_CODE_NUM4", 1, &[]),
    ("_CODE_NUM5", 1, &[]),
    ("_CODE_NUM6", 1, &[]),
    ("_CODE_NUM7", 1, &[]),
    ("_CODE_NUM8", 1, &[]),
    ("_CODE_NUM9", 1, &[]),
    ("_CODE_NUMADD", 1, &[]),
    ("_CODE_NUMSUB", 1, &[]),
    ("_CODE_NUMMUL", 1, &[]),
    ("_CODE_NUMDIV", 1, &[]),
    ("_CODE_NUMDEC", 1, &[]),
    ("_CODE_BS", 1, &[]),
    ("_CODE_TAB", 1, &[]),
    ("_CODE_ENTER", 1, &[]),
    ("_CODE_SPACE", 1, &[]),
    ("_CODE_SHIFT", 1, &[]),
    ("_CODE_CTRL", 1, &[]),
    ("_CODE_ALT", 1, &[]),
    ("_CODE_LEFT", 1, &[]),
    ("_CODE_RIGHT", 1, &[]),
    ("_CODE_UP", 1, &[]),
    ("_CODE_DOWN", 1, &[]),
    ("_CODE_INSERT", 1, &[]),
    ("_CODE_DELETE", 1, &[]),
    ("_CODE_HELP", 1, &[]),
    ("_CODE_SCROLL", 1, &[]),
    ("_CODE_NUMLOCK", 1, &[]),
    ("_CODE_ESC", 1, &[]),
    ("_CODE_PAGEUP", 1, &[]),
    ("_CODE_PAGEDOWN", 1, &[]),
    ("_CODE_HOME", 1, &[]),
    ("_CODE_END", 1, &[]),
    ("_CODE_HYPHEN", 1, &[]),
    ("_CODE_CIRCUMFLEX", 1, &[]),
    ("_CODE_YEN", 1, &[]),
    ("_CODE_AT", 1, &[]),
    ("_CODE_LEFTBRACKET", 1, &[]),
    ("_CODE_SEMICOLON", 1, &[]),
    ("_CODE_COLON", 1, &[]),
    ("_CODE_RIGHTBRACKET", 1, &[]),
    ("_CODE_COMMA", 1, &[]),
    ("_CODE_PERIOD", 1, &[]),
    ("_CODE_SLASH", 1, &[]),
    ("_CODE_BACKSLASH", 1, &[]),
    ("_CODE_PAD_UP", 1, &[16]),
    ("_CODE_PAD_DOWN", 1, &[16]),
    ("_CODE_PAD_LEFT", 1, &[16]),
    ("_CODE_PAD_RIGHT", 1, &[16]),
    ("_CODE_PAD_BUTTON", 1, &[16, 32]),
];

#[derive(Clone, Debug)]
pub struct SysVarTable {
    pub decls: Vec<SysVarDecl>,
}

impl SysVarTable {
    pub fn builtin_abi() -> Self {
        Self {
            decls: DECLS_0474
                .iter()
                .map(|(name, value_type, dims)| SysVarDecl {
                    name: (*name).to_string(),
                    value_type: *value_type,
                    dims: dims.to_vec(),
                })
                .collect(),
        }
    }

    pub fn id(&self, name: &str) -> Option<u16> {
        self.decls
            .iter()
            .position(|d| d.name == name)
            .map(|i| i as u16)
    }

    pub fn get(&self, id: u16) -> Option<&SysVarDecl> {
        self.decls.get(id as usize)
    }

    pub fn len(&self) -> usize {
        self.decls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.decls.is_empty()
    }

    pub fn verify_against_ysvr(&self, vars: &VarImage) -> Result<(), yu_log::Diag> {
        let mut seen = vec![false; self.len()];
        for rec in vars.records.iter().filter(|r| r.kind == 1) {
            let id = rec.var_id as usize;
            if id >= self.len() {
                continue;
            }
            let decl = &self.decls[id];
            if rec.value_type != decl.value_type || rec.dims != decl.dims {
                return Err(mismatch(format!(
                    "id {id} ({}) mismatch: fixed 0474 ABI(type {}, dims {:?}) vs ysv(type {}, dims {:?})",
                    decl.name, decl.value_type, decl.dims, rec.value_type, rec.dims
                )));
            }
            seen[id] = true;
        }
        if let Some(missing) = seen.iter().position(|hit| !hit) {
            return Err(mismatch(format!(
                "id {missing} ({}) has no mirror record in ysv",
                self.decls[missing].name
            )));
        }
        Ok(())
    }
}

fn mismatch(detail: String) -> yu_log::Diag {
    diag::fatal(
        code::table::VERSION,
        Boundary::Table,
        format!("system variable ABI validation failed: {detail} (DIV-RT-016)"),
    )
    .at_table("ysv.ybn")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = bytes.to_vec();
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = h;
        for i in 0..64 {
            let s1 = a[4].rotate_right(6) ^ a[4].rotate_right(11) ^ a[4].rotate_right(25);
            let ch = (a[4] & a[5]) ^ (!a[4] & a[6]);
            let t1 = a[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a[0].rotate_right(2) ^ a[0].rotate_right(13) ^ a[0].rotate_right(22);
            let maj = (a[0] & a[1]) ^ (a[0] & a[2]) ^ (a[1] & a[2]);
            let t2 = s0.wrapping_add(maj);
            a[7] = a[6];
            a[6] = a[5];
            a[5] = a[4];
            a[4] = a[3].wrapping_add(t1);
            a[3] = a[2];
            a[2] = a[1];
            a[1] = a[0];
            a[0] = t1.wrapping_add(t2);
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(a[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn builtin_abi_has_expected_slots() {
        let t = SysVarTable::builtin_abi();
        assert_eq!(ABI_VERSION, 474);
        assert_eq!(t.len(), 526);
        assert_eq!(t.id("_TIME"), Some(0));
        assert_eq!(t.get(1).unwrap().dims, vec![5]);
        assert_eq!(t.id("_PAI"), Some(10));
        assert_eq!(t.id("_LC"), Some(48));
        assert_eq!(t.id("_PINT"), Some(50));
        assert_eq!(t.id("_KEY_A"), Some(145));
        assert_eq!(t.id("_KEY_ANY"), Some(253));
        assert_eq!(t.id("_PAD_BUTTON"), Some(258));
        assert_eq!(t.id("_CODE_PAD_BUTTON"), Some(525));
        assert_eq!(t.get(48).unwrap().value_type, 1);
    }

    #[test]
    fn fixed_abi_validates_ysv_and_rejects_mismatch() {
        let table = SysVarTable::builtin_abi();
        let records = table
            .decls
            .iter()
            .enumerate()
            .map(|(i, d)| crate::tables::VarRecord {
                kind: 1,
                group: 0,
                script_id: 0,
                var_id: i as u16,
                value_type: d.value_type,
                dims: d.dims.clone(),
                init: crate::tables::VarInit::None,
            })
            .collect();
        let mut vars = VarImage {
            version: ABI_VERSION,
            records,
        };
        table.verify_against_ysvr(&vars).unwrap();
        vars.records[0].dims = vec![99];
        assert!(table.verify_against_ysvr(&vars).is_err());
    }
}
