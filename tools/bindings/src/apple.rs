use std::process::Command;

const HEADERS: &str = "#include <AudioUnit/AudioUnit.h>\n#include <CoreGraphics/CoreGraphics.h>\n";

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
        .allowlist_function("Audio(ComponentFindNext|ComponentInstanceNew|ComponentInstanceDispose|UnitGetProperty|UnitSetProperty|UnitInitialize|UnitUninitialize|OutputUnitStart|OutputUnitStop)|CGWarpMouseCursorPosition")
        .clang_arg("-Wno-deprecated-declarations")
        .allowlist_type("^(AudioComponentDescription|AudioStreamBasicDescription|AudioBuffer|AudioBufferList|AudioUnit|AudioComponent|AudioComponentInstance|AURenderCallbackStruct|AURenderCallback|OSStatus|CGPoint|CGError|AudioUnitRenderActionFlags|AudioTimeStamp|AudioUnitPropertyID|AudioUnitScope|AudioUnitElement|AudioFormatID|AudioFormatFlags)$")
        .allowlist_var("kAudioUnit(Property_StreamFormat|Property_SetRenderCallback|Scope_Input|SubType_DefaultOutput|Type_Output|Manufacturer_Apple)|kAudioFormatLinearPCM|kAudioFormatFlagIs(Float|Packed)$")
        .merge_extern_blocks(true)
        .no_partialeq("(AURenderCallbackStruct|AURenderCallback)")
        .generate()
        .expect("apple bindings")
}
