use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::project::Project;
use yu_test_support::evidence;

#[test]
fn skip_reuses_output_and_preserves_the_dirty_frame() {
    let root = std::env::temp_dir().join(format!("yu-skip-frame-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    let project = Project::discover(&root, None).unwrap();
    let opts = EngineOptions {
        render: true,
        ..EngineOptions::default()
    };
    let tuning = opts.tuning;
    let mut engine = Engine::with_renderer(project, opts, move |store| {
        yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
    })
    .unwrap();
    engine.tick().unwrap();
    let before_frame = engine.render.last_frame.as_ref().unwrap().frame;
    let before_surface = engine.render.last_surface.clone().unwrap();

    engine.vm.as_mut().unwrap().clock.set_fps(60, true);
    let args = [
        yu_model::event::ArgValue::new(0, yu_model::value::Value::Str(b"SKIP_TEST".to_vec())),
        yu_model::event::ArgValue::new(5, yu_model::value::Value::Int(1)),
        yu_model::event::ArgValue::new(29, yu_model::value::Value::Str(Vec::new())),
        yu_model::event::ArgValue::new(6, yu_model::value::Value::Int(1)),
        yu_model::event::ArgValue::new(7, yu_model::value::Value::Int(1)),
        yu_model::event::ArgValue::new(1, yu_model::value::Value::Int(1)),
    ];
    engine
        .state
        .as_ref()
        .unwrap()
        .borrow_mut()
        .apply_cg_parts(b"SKIP_TEST", None, &args, engine.frame, None, None);
    let path = yu_gfx::path::normalize(b"SKIP_TEST", None, false).path;
    assert!(
        engine.state.as_ref().unwrap().borrow().tree.layer(&path).is_some(),
        "the test layer must be created"
    );
    let skipped = engine.tick().unwrap();
    assert!(!skipped.report.rendered);
    assert_eq!(skipped.surface.rgba, before_surface.rgba);
    assert_eq!(engine.render.last_frame.as_ref().unwrap().frame, before_frame);
    assert!(!engine.vm.as_ref().unwrap().clock.skip());
    let skipped_contract = engine.state.as_ref().unwrap().borrow().frame();
    assert!(!skipped_contract.same_output(engine.render.last_frame.as_ref().unwrap()));

    let next = engine.tick().unwrap();
    assert!(next.report.rendered, "the skipped frame stays dirty");

    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn decoder_table_matches_the_real_decoder_on_every_command() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let sdk = evidence!("p3_decoder_table_vectors.flat.tsv");
    let game = evidence!("p3_decoder_table_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        if !path.starts_with("jump_table") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    let diff = evidence!("p3_decoder_table_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "5");
    assert_eq!(get(&diff, "compared_cases"), "6");
    assert_eq!(get(&diff, "differing_leaves"), "1");
    assert_eq!(get(&diff, "leaves.0.path"), "\"jump_table\"");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.decoder"), get(&check, "code.decoder.generated"));
    assert_eq!(int(get(&sdk, "ysc_version")), 474);
    assert_eq!(int(get(&sdk, "command_count")), 104);
    assert_eq!(int(get(&sdk, "keyword_count")), 925);

    let mut checked_commands = 0usize;
    for i in 0..104usize {
        let base = format!("commands.{i}");
        assert_eq!(int(get(&sdk, &format!("{base}.cmd_id"))), i as i64);
        let name = get(&sdk, &format!("{base}.name")).trim_matches('"').to_owned();
        let kw_text = get(&sdk, &format!("{base}.kw"));
        assert!(!name.is_empty());
        assert!(kw_text.starts_with('[') && kw_text.ends_with(']'));
        assert_eq!(int(get(&sdk, &format!("{base}.none.ret"))), 0);
        assert_eq!(get(&sdk, &format!("{base}.none.errors")), "[]");
        if get(&sdk, &format!("{base}.used")) == "true" {
            checked_commands += 1;
        }
    }
    assert_eq!(checked_commands, 70);
}

#[test]
#[ignore = "requires local game data for engine-boot command table cross-check"]
fn decoder_table_engine_boot_matches_evidence() {
    use yu_test_support::evidence::children;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let sdk = evidence!("p3_decoder_table_vectors.flat.tsv");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game");
    assert!(root.join("yscfg.dat").is_file(), "expected local game data in game/");
    let project = Project::discover(&root, None).unwrap();
    let opts = EngineOptions {
        render: false,
        ..EngineOptions::default()
    };
    let tuning = opts.tuning;
    let engine = Engine::with_renderer(project, opts, move |store| {
        yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
    })
    .unwrap();
    let table = engine.vm.as_ref().unwrap().tables().boot.yscm.format.clone();
    let expected_error = |kind: i64, below: bool| -> Option<i64> {
        match kind {
            1 | 2 => below.then_some(0x18a92),
            3..=23 => Some(0x18a88),
            24 => (!below).then_some(0x18a9c),
            25 => (!below).then_some(0x18aa6),
            26 | 27 => Some(0x18a88),
            28 => Some(if below { 0x18b64 } else { 0x18b5a }),
            _ => None,
        }
    };
    let commands = children(&sdk, "commands");
    assert_eq!(commands.len(), 104);
    assert_eq!(table.commands.len(), 104);
    let mut used = 0;
    let mut range_keywords = 0;
    let mut range_checks = 0;
    for (i, cmd) in table.commands.iter().enumerate() {
        let base = format!("commands.{i}");
        assert_eq!(int(get(&sdk, &format!("{base}.cmd_id"))), i as i64);
        assert_eq!(
            get(&sdk, &format!("{base}.name")),
            &format!("\"{}\"", cmd.name),
            "{base}"
        );
        let kw_text = format!(
            "[{}]",
            cmd.args
                .iter()
                .map(|a| format!("[\"{}\",{},{}]", a.name, a.flag, a.kind))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(get(&sdk, &format!("{base}.kw")), &kw_text, "{base}.kw");
        assert_eq!(int(get(&sdk, &format!("{base}.none.ret"))), 0, "{base}.none");
        assert_eq!(get(&sdk, &format!("{base}.none.errors")), "[]");
        assert_eq!(int(get(&sdk, &format!("{base}.full.ret"))), 0, "{base}.full");
        assert_eq!(get(&sdk, &format!("{base}.full.errors")), "[]");
        let has = |path: String| sdk.iter().any(|(k, _)| *k == path);
        for (j, arg) in cmd.args.iter().enumerate() {
            if arg.flag & 1 != 0 {
                assert_eq!(get(&sdk, &format!("{base}.full.strs.{j}")), "\"S\"", "{base}.strs.{j}");
            } else if arg.flag & 2 == 0 {
                assert!(has(format!("{base}.full.ints.{j}")), "{base}.ints.{j} decoded");
            } else {
                assert!(
                    ints(get(&sdk, &format!("{base}.full.var_ref_skipped"))).contains(&(j as i64)),
                    "{base}: the var-reference keyword {j} is listed as skipped"
                );
            }
        }
        if get(&sdk, &format!("{base}.used")) == "true" {
            used += 1;
            let ranged = children(&sdk, &format!("{base}.range"));
            range_keywords += ranged.len();
            for kw_index in ranged {
                let r = format!("{base}.range.{kw_index}");
                assert_eq!(
                    get(&sdk, &format!("{r}.name")),
                    &format!("\"{}\"", cmd.args[kw_index].name)
                );
                assert_eq!(int(get(&sdk, &format!("{r}.kind"))), i64::from(cmd.args[kw_index].kind));
                for (which, below) in [("low", true), ("high", false)] {
                    if has(format!("{r}.{which}.ret")) {
                        range_checks += 1;
                        assert_eq!(int(get(&sdk, &format!("{r}.{which}.ret"))), -1, "{r}.{which}");
                        if let Some(code) = expected_error(i64::from(cmd.args[kw_index].kind), below) {
                            assert_eq!(ints(get(&sdk, &format!("{r}.{which}.errors"))), [code], "{r}.{which}");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(used, 70);
    assert_eq!(range_keywords, 195);
    assert_eq!(range_checks, 360);
}

struct FlakyRenderer {
    inner: yu_test_support::soft::SoftRenderer,
    fail_once: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl yu_render::driver::FrameRenderer for FlakyRenderer {
    fn text_composer(&mut self) -> yu_render::driver::TextComposerRef<'_> {
        yu_render::driver::TextComposerRef::Owned(self.inner.text_composer())
    }

    fn reset(&mut self) {
        self.inner.reset();
    }

    fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        self.inner.preload_assets(keys)
    }

    fn asset_cached(&self, key: &[u8]) -> bool {
        self.inner.asset_cached(key)
    }

    fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        self.inner.prefetch_assets(keys)
    }

    fn prefetch_enabled(&self) -> bool {
        self.inner.prefetch_enabled()
    }

    fn warm_text(&mut self) {
        self.inner.warm_text();
    }

    fn textures_mut(&mut self) -> &mut yu_render::core::TextureStore {
        self.inner.textures_mut()
    }

    fn render(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
    ) -> Result<yu_render::driver::FrameRenderOutput, yu_diag::Diag> {
        if self.fail_once.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err(
                yu_diag::Diag::recoverable("test.render.recoverable", yu_diag::Boundary::Domain)
                    .with_detail("injected recoverable render failure"),
            );
        }
        self.inner.render(frame)
    }
}

#[test]
fn recoverable_render_failure_reuses_previous_frame_and_retries_dirty_state() {
    let root = std::env::temp_dir().join(format!("yu-recoverable-render-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    let project = yu_engine::project::Project::discover(&root, None).unwrap();
    let fail_once = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = std::sync::Arc::clone(&fail_once);
    let options = yu_engine::engine::EngineOptions {
        render: true,
        ..Default::default()
    };
    let tuning = options.tuning;
    let mut engine = yu_engine::engine::Engine::with_renderer(project, options, move |store| FlakyRenderer {
        inner: yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning),
        fail_once: flag,
    })
    .unwrap();
    engine.tick().unwrap();

    let make_dirty = |engine: &mut yu_engine::engine::Engine, alpha: i64| {
        let cg_args = [
            yu_model::event::ArgValue::new(0, yu_model::value::Value::Str(b"RECOVER_TEST".to_vec())),
            yu_model::event::ArgValue::new(5, yu_model::value::Value::Int(alpha)),
            yu_model::event::ArgValue::new(29, yu_model::value::Value::Str(Vec::new())),
            yu_model::event::ArgValue::new(6, yu_model::value::Value::Int(1)),
            yu_model::event::ArgValue::new(7, yu_model::value::Value::Int(1)),
            yu_model::event::ArgValue::new(1, yu_model::value::Value::Int(1)),
        ];
        engine.state.as_ref().unwrap().borrow_mut().apply_cg_parts(
            b"RECOVER_TEST",
            None,
            &cg_args,
            engine.frame,
            None,
            None,
        );
    };
    make_dirty(&mut engine, 1);
    let first = engine.tick().unwrap();
    assert!(first.report.rendered);

    make_dirty(&mut engine, 2);
    fail_once.store(true, std::sync::atomic::Ordering::SeqCst);
    let fallback = engine.tick().unwrap();
    assert!(
        !fallback.report.rendered,
        "recoverable failure reuses cached render output without claiming a new render"
    );

    let retried = engine.tick().unwrap();
    assert!(
        retried.report.rendered,
        "unrendered dirty frame remains dirty and renders on the following tick"
    );
    let _ = std::fs::remove_dir_all(&root);
}
