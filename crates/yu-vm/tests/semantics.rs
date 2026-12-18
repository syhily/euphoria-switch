use yu_vm::semantics::*;

#[test]
fn sjis_mode_follows_yscm_version() {
    for version in [450, 466, 474, 479, 480, 481, 486, 494, 495] {
        let p = SemanticProfile::from_yscm_version(version);
        assert_eq!(p.ysc_version, version);
        assert_eq!(p.window_payload, WindowPayloadMode::Exact, "{version}");
        assert_eq!(p.text, TextMode::Attributes, "{version}");
        assert_eq!(p.textinfo, TextInfoMode::Query, "{version}");
        assert_eq!(p.returncode, ReturnCodeMode::Legacy, "{version}");
        assert_eq!(p.varinfo_sjis, SjisCodeMode::Inert, "{version}");
        assert_eq!(p.script_decls, ScriptDeclMode::Runtime, "{version}");
        assert_eq!(p.ref_int_param, RefIntParamMode::Value, "{version}");
        assert_eq!(p.save_image, SaveImageMode::ContainerProfile, "{version}");
        assert!(!p.save_mem_pack, "{version}");
    }
    let p = SemanticProfile::from_yscm_version(555);
    assert_eq!(p.ysc_version, 555);
    assert_eq!(p.window_payload, WindowPayloadMode::RecordDelimited);
    assert_eq!(p.text, TextMode::FileArray);
    assert_eq!(p.textinfo, TextInfoMode::Inert);
    assert_eq!(p.returncode, ReturnCodeMode::EndOnly);
    assert_eq!(p.varinfo_sjis, SjisCodeMode::FirstChar);
    assert_eq!(p.script_decls, ScriptDeclMode::LoadTime);
    assert_eq!(p.ref_int_param, RefIntParamMode::SlotId);
    assert_eq!(p.save_image, SaveImageMode::V555);
    assert!(p.save_mem_pack);

    let p = SemanticProfile::from_yscm_version(500);
    assert_eq!(p.ysc_version, 500);
    assert_eq!(p.window_payload, WindowPayloadMode::RecordDelimited);
    assert_eq!(p.text, TextMode::FileArray);
    assert_eq!(p.textinfo, TextInfoMode::Inert);
    assert_eq!(p.returncode, ReturnCodeMode::EndOnly);
    assert_eq!(p.varinfo_sjis, SjisCodeMode::FirstChar);
    assert_eq!(p.script_decls, ScriptDeclMode::LoadTime);
    assert_eq!(p.ref_int_param, RefIntParamMode::SlotId);
    assert!(p.partial_index);
    assert_eq!(p.save_image, SaveImageMode::ContainerProfile);
    assert!(p.save_mem_pack);
    assert!(
        !p.is_v555(),
        "the exact-555 predicate must not swallow 0.500"
    );
    assert!(p.is_v555_family());

    for version in [501, 530, 554] {
        let p = SemanticProfile::from_yscm_version(version);
        assert_eq!(p.ysc_version, version);
        assert_eq!(
            p.window_payload,
            WindowPayloadMode::RecordDelimited,
            "{version}"
        );
        assert_eq!(p.text, TextMode::FileArray, "{version}");
        assert_eq!(p.textinfo, TextInfoMode::Inert, "{version}");
        assert_eq!(p.returncode, ReturnCodeMode::EndOnly, "{version}");
        assert_eq!(p.varinfo_sjis, SjisCodeMode::FirstChar, "{version}");
        assert_eq!(p.script_decls, ScriptDeclMode::LoadTime, "{version}");
        assert_eq!(p.ref_int_param, RefIntParamMode::SlotId, "{version}");
        assert!(p.partial_index, "{version}");
        assert_eq!(p.save_image, SaveImageMode::ContainerProfile, "{version}");
        assert!(p.save_mem_pack, "{version}");
        assert!(
            !p.is_v555(),
            "{version}: the exact-555 predicate must not swallow 554"
        );
        assert!(p.is_v555_family(), "{version}");
    }

    for version in [556, 600] {
        assert!(!is_v555_family_version(version), "{version}");
        let p = SemanticProfile::from_yscm_version(version);
        assert_eq!(p.ysc_version, version);
        assert_eq!(p.window_payload, WindowPayloadMode::Exact, "{version}");
        assert_eq!(p.text, TextMode::Attributes, "{version}");
        assert_eq!(p.textinfo, TextInfoMode::Query, "{version}");
        assert_eq!(p.returncode, ReturnCodeMode::Legacy, "{version}");
        assert_eq!(p.varinfo_sjis, SjisCodeMode::Inert, "{version}");
        assert_eq!(p.script_decls, ScriptDeclMode::Runtime, "{version}");
        assert_eq!(p.ref_int_param, RefIntParamMode::Value, "{version}");
        assert_eq!(p.save_image, SaveImageMode::ContainerProfile, "{version}");
        assert!(!p.save_mem_pack, "{version}");
    }
}
