use std::path::Path;

const FUNCTIONS: &str = "audout(Initialize|Exit|OpenAudioOut|StartAudioOut|StopAudioOut|AppendAudioOutBuffer|GetReleasedAudioOutBuffer|FlushAudioOutBuffers)\
|hid(InitializeTouchScreen|GetTouchScreenStates)\
|pad(ConfigureInput|InitializeWithMask|Update)\
|applet(MainLoop|Hook|Unhook|GetFocusState)\
|swkbd(Create|Close|ConfigMakePresetDefault|ConfigSetHeaderText|ConfigSetGuideText|ConfigSetInitialText|Show)\
|account(Initialize|Exit|GetPreselectedUser|TrySelectUserWithoutInteraction)\
|fs(CreateSaveDataFileSystem|devCommitDevice|devMountSaveData|devUnmountDevice)\
|nwindow(GetDefault|GetDimensions)\
|romfs(MountSelf|Unmount)\
|randomGet\
|svc(ExitProcess|StoreProcessDataCache)";

const TYPES: &str = "AudioOutBuffer|AudioOutState|PcmFormat\
|HidTouchState|HidTouchScreenState|HidAnalogStickState|HidNpadStyleTag|PadState\
|AppletHookCookie|AppletHookFn|AppletHookType|AppletFocusState\
|SwkbdConfig|SwkbdType|SwkbdTextDrawType\
|AccountUid|AccountServiceType\
|FsSaveDataAttribute|FsSaveDataCreationInfo|FsSaveDataMetaInfo|FsSaveDataType|FsSaveDataSpaceId|FsSaveDataMetaType\
|NWindow|ThreadExceptionDump|CpuRegister|FpuRegister";

const HEADERS: &[&str] = &[
    "switch/types.h",
    "switch/result.h",
    "switch/kernel/svc.h",
    "switch/kernel/random.h",
    "switch/services/hid.h",
    "switch/runtime/pad.h",
    "switch/services/applet.h",
    "switch/audio/audio.h",
    "switch/services/audout.h",
    "switch/applets/swkbd.h",
    "switch/services/acc.h",
    "switch/services/fs.h",
    "switch/runtime/devices/fs_dev.h",
    "switch/runtime/devices/romfs_dev.h",
    "switch/display/native_window.h",
    "switch/arm/thread_context.h",
];

pub fn generate(include: &Path) -> bindgen::Bindings {
    let contents = HEADERS
        .iter()
        .map(|h| format!("#include \"{h}\"\n"))
        .collect::<String>();
    crate::base()
        .header_contents("yu_libnx.h", &contents)
        .clang_arg(format!("-I{}", include.display()))
        .clang_arg(format!("-I{}", crate::repo_root().join("tools/bindings/shim/libnx").display()))
        .clang_arg("-D__SWITCH__")
        .allowlist_function(FUNCTIONS)
        .allowlist_type(TYPES)
        .allowlist_var("PAD_ANY_ID_MASK")
        .opaque_type("NWindow")
        .rustified_non_exhaustive_enum("(SwkbdType|SwkbdTextDrawType|AppletHookType|AppletFocusState|AudioOutState|PcmFormat|HidNpadStyleTag|AccountServiceType|FsSaveDataType|FsSaveDataSpaceId|FsSaveDataMetaType)")
        .blocklist_type("(Permission|Event|Service|TransferMemory|LibAppletMode)")
        .blocklist_var("(Permission_|LibAppletMode_).*")
        .derive_default(true)
        .no_partialeq("(AppletHookFn|SwkbdTextCheckCb|AppletHookCookie|SwkbdArgV0)")
        .merge_extern_blocks(true)
        .generate()
        .expect("libnx bindings")
}
