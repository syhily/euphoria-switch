use core::ffi::c_void;

pub type SwkbdResult = u32;

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwkbdType {
    Normal = 0,
    NumPad = 1,
    Qwerty = 2,
    Unknown3 = 3,
    Latin = 4,
    ZhHans = 5,
    ZhHant = 6,
    Korean = 7,
    All = 8,
    Unknown9 = 9,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwkbdTextDrawType {
    Line = 0,
    Box = 1,
    DownloadCode = 2,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwkbdArgCommon {
    pub r#type: SwkbdType,
    pub ok_button_text: [u16; 9],
    pub left_button_text: u16,
    pub right_button_text: u16,
    pub dic_flag: u8,
    pub pad_x1b: u8,
    pub key_set_disable_bitmask: u32,
    pub initial_cursor_pos: u32,
    pub header_text: [u16; 65],
    pub sub_text: [u16; 129],
    pub guide_text: [u16; 257],
    pub pad_x3aa: u16,
    pub string_len_max: u32,
    pub string_len_min: u32,
    pub password_flag: u32,
    pub text_draw_type: SwkbdTextDrawType,
    pub return_button_flag: u16,
    pub blur_background: u8,
    pub pad_x3bf: u8,
    pub initial_string_offset: u32,
    pub initial_string_size: u32,
    pub user_dic_offset: u32,
    pub user_dic_entries: i32,
    pub text_check_flag: u8,
    pub tail_pad: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwkbdArgV0 {
    pub arg: SwkbdArgCommon,
    pub pad_x3d1: [u8; 7],
    pub text_check_cb: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwkbdArgV7 {
    pub arg: SwkbdArgCommon,
    pub pad_x3d1: [u8; 7],
    pub text_check_cb: usize,
    pub text_grouping: [u32; 8],
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct SwkbdCustomizedDictionarySet {
    pub buffer: *mut c_void,
    pub buffer_size: u32,
    pub entries: [u64; 0x18],
    pub total_entries: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwkbdConfig {
    pub arg: SwkbdArgV7,
    pub workbuf: *mut u8,
    pub workbuf_size: usize,
    pub max_dictwords: i32,
    pub customized_dictionary_set: SwkbdCustomizedDictionarySet,
    pub unk_flag: u8,
    pub trigger: u8,
    pub version: u32,
}

impl Default for SwkbdConfig {
    fn default() -> Self {
        Self {
            arg: SwkbdArgV7 {
                arg: SwkbdArgCommon {
                    r#type: SwkbdType::Normal,
                    ok_button_text: [0; 9],
                    left_button_text: 0,
                    right_button_text: 0,
                    dic_flag: 0,
                    pad_x1b: 0,
                    key_set_disable_bitmask: 0,
                    initial_cursor_pos: 0,
                    header_text: [0; 65],
                    sub_text: [0; 129],
                    guide_text: [0; 257],
                    pad_x3aa: 0,
                    string_len_max: 0,
                    string_len_min: 0,
                    password_flag: 0,
                    text_draw_type: SwkbdTextDrawType::Box,
                    return_button_flag: 0,
                    blur_background: 0,
                    pad_x3bf: 0,
                    initial_string_offset: 0,
                    initial_string_size: 0,
                    user_dic_offset: 0,
                    user_dic_entries: 0,
                    text_check_flag: 0,
                    tail_pad: [0; 3],
                },
                pad_x3d1: [0; 7],
                text_check_cb: 0,
                text_grouping: [0; 8],
            },
            workbuf: core::ptr::null_mut(),
            workbuf_size: 0,
            max_dictwords: 0,
            customized_dictionary_set: SwkbdCustomizedDictionarySet {
                buffer: core::ptr::null_mut(),
                buffer_size: 0,
                entries: [0; 0x18],
                total_entries: 0,
            },
            unk_flag: 0,
            trigger: 0,
            version: 0,
        }
    }
}

const _: () = assert!(core::mem::size_of::<SwkbdType>() == 4);
const _: () = assert!(SwkbdType::Normal as i32 == 0);
const _: () = assert!(SwkbdType::NumPad as i32 == 1);
const _: () = assert!(SwkbdType::Qwerty as i32 == 2);
const _: () = assert!(SwkbdType::Unknown3 as i32 == 3);
const _: () = assert!(SwkbdType::Latin as i32 == 4);
const _: () = assert!(SwkbdType::ZhHans as i32 == 5);
const _: () = assert!(SwkbdType::ZhHant as i32 == 6);
const _: () = assert!(SwkbdType::Korean as i32 == 7);
const _: () = assert!(SwkbdType::All as i32 == 8);
const _: () = assert!(SwkbdType::Unknown9 as i32 == 9);
const _: () = assert!(core::mem::size_of::<SwkbdTextDrawType>() == 4);
const _: () = assert!(SwkbdTextDrawType::Line as i32 == 0);
const _: () = assert!(SwkbdTextDrawType::Box as i32 == 1);
const _: () = assert!(SwkbdTextDrawType::DownloadCode as i32 == 2);
const _: () = assert!(core::mem::size_of::<SwkbdArgCommon>() == 980);
const _: () = assert!(core::mem::align_of::<SwkbdArgCommon>() == 4);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, r#type) == 0);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, ok_button_text) == 4);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, left_button_text) == 22);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, right_button_text) == 24);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, dic_flag) == 26);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, key_set_disable_bitmask) == 28);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, initial_cursor_pos) == 32);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, header_text) == 36);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, sub_text) == 166);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, guide_text) == 424);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, string_len_max) == 940);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, string_len_min) == 944);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, password_flag) == 948);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, text_draw_type) == 952);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, return_button_flag) == 956);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, blur_background) == 958);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, initial_string_offset) == 960);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, initial_string_size) == 964);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, user_dic_offset) == 968);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, user_dic_entries) == 972);
const _: () = assert!(core::mem::offset_of!(SwkbdArgCommon, text_check_flag) == 976);

const _: () = assert!(core::mem::size_of::<SwkbdArgV0>() == 1000);
const _: () = assert!(core::mem::align_of::<SwkbdArgV0>() == 8);
const _: () = assert!(core::mem::offset_of!(SwkbdArgV0, text_check_cb) == 992);
const _: () = assert!(core::mem::size_of::<SwkbdArgV7>() == 1032);
const _: () = assert!(core::mem::offset_of!(SwkbdArgV7, text_grouping) == 1000);

const _: () = assert!(core::mem::size_of::<SwkbdCustomizedDictionarySet>() == 206);
const _: () = assert!(core::mem::align_of::<SwkbdCustomizedDictionarySet>() == 1);

const _: () = assert!(core::mem::size_of::<SwkbdConfig>() == 1264);
const _: () = assert!(core::mem::align_of::<SwkbdConfig>() == 8);
const _: () = assert!(core::mem::offset_of!(SwkbdConfig, arg) == 0);
const _: () = assert!(core::mem::offset_of!(SwkbdConfig, workbuf) == 1032);
const _: () = assert!(core::mem::offset_of!(SwkbdConfig, workbuf_size) == 1040);
const _: () = assert!(core::mem::offset_of!(SwkbdConfig, max_dictwords) == 1048);
const _: () = assert!(core::mem::offset_of!(SwkbdConfig, customized_dictionary_set) == 1052);
const _: () = assert!(core::mem::offset_of!(SwkbdConfig, unk_flag) == 1258);
const _: () = assert!(core::mem::offset_of!(SwkbdConfig, trigger) == 1259);
const _: () = assert!(core::mem::offset_of!(SwkbdConfig, version) == 1260);
