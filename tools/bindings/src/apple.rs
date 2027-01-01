use std::process::Command;

const HEADERS: &str = "#include <AudioUnit/AudioUnit.h>\n#include <CoreGraphics/CoreGraphics.h>\n#include <mach/mach_init.h>\n#include <mach/task.h>\n#include <mach/task_info.h>\n#include <mach/vm_map.h>\n#include <malloc/malloc.h>\n";

pub fn generate() -> bindgen::Bindings {
    let sdk = String::from_utf8(
        Command::new("xcrun")
            .args(["--sdk", "macosx", "--show-sdk-path"])
            .output()
            .expect("xcrun --show-sdk-path")
            .stdout,
    )
    .expect("utf-8 sdk path");
    let sdk = sdk.trim();
    crate::base()
        .header_contents("yu_apple.h", HEADERS)
        .clang_arg(format!("-F{sdk}/System/Library/Frameworks"))
        .clang_arg(format!("-I{sdk}/usr/include"))
        .clang_arg("-x")
        .clang_arg("objective-c")
        .allowlist_function("Audio(ComponentFindNext|ComponentInstanceNew|ComponentInstanceDispose|UnitGetProperty|UnitSetProperty|UnitInitialize|UnitUninitialize|OutputUnitStart|OutputUnitStop)|CGWarpMouseCursorPosition|task_info|task_threads|vm_deallocate|mstats")
        .clang_arg("-Wno-deprecated-declarations")
        .allowlist_type("^(AudioComponentDescription|AudioStreamBasicDescription|AudioBuffer|AudioBufferList|AudioUnit|AudioComponent|AudioComponentInstance|AURenderCallbackStruct|AURenderCallback|OSStatus|CGPoint|CGError|AudioUnitRenderActionFlags|AudioTimeStamp|AudioUnitPropertyID|AudioUnitScope|AudioUnitElement|AudioFormatID|AudioFormatFlags|task_vm_info|task_vm_info_data_t|task_vm_info_t|task_info_t|task_flavor_t|task_name_t|thread_act_array_t|thread_act_t|mach_port_t|mach_port_array_t|mach_msg_type_number_t|kern_return_t|vm_address_t|vm_size_t|integer_t|natural_t|mstats)$")
        .allowlist_var("kAudioUnit(Property_StreamFormat|Property_SetRenderCallback|Scope_Input|SubType_DefaultOutput|Type_Output|Manufacturer_Apple)|kAudioFormatLinearPCM|kAudioFormatFlagIs(Float|Packed)$|mach_task_self_|TASK_VM_INFO$")
        .merge_extern_blocks(true)
        .no_partialeq("(AURenderCallbackStruct|AURenderCallback)")
        .generate()
        .expect("apple bindings")
}
