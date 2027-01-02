use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::project::Project;
use yu_gfx::ParamTable;
use yu_gfx::ResidentAssets;
use yu_gfx::SizeU32;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::core::RenderTuning;
use yu_test_support::soft::SoftRenderer;

const ASSETS: usize = 4;

const SIDE: u32 = 1024;

struct Fixture(std::path::PathBuf);

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("yu-auxiliary-budget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
        for index in 0..ASSETS {
            let bmp = yu_test_support::synthetic::bmp32_bgra(SIDE, SIDE, |x, y| [x as u8, y as u8, index as u8, 255]);
            std::fs::write(root.join(format!("big{index}.bmp")), bmp).unwrap();
        }
        Self(root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn show(engine: &Engine, index: usize, frame: u64) {
    let table = ParamTable::from_tables(&engine.vm.as_ref().unwrap().tables().boot);
    let arg = |name: &str, value: Value| {
        let slot = table
            .params("CG")
            .unwrap()
            .iter()
            .position(|param| param.name == name)
            .unwrap() as u8;
        yu_model::event::ArgValue::new(slot, value)
    };
    let file = format!("big{index}.bmp").into_bytes();
    engine
        .state
        .as_ref()
        .unwrap()
        .borrow_mut()
        .on_event(&VmEvent::DomainCall {
            frame,
            domain: Domain::Graphics,
            name: "CG".into(),
            args: vec![
                arg("ID", Value::Str(b"src".to_vec())),
                arg("FILE", Value::Str(file)),
                arg("Z", Value::Int(1)),
                arg("SX", Value::Int(0)),
                arg("SY", Value::Int(0)),
            ],
            script: None,
            pc: None,
        });
}

fn engine(root: &std::path::Path) -> Engine {
    let tuning = RenderTuning {
        prefetch: false,
        asset_cache_mb: 1,
        ..RenderTuning::default()
    };
    Engine::with_renderer(
        Project::discover(root, None).unwrap(),
        EngineOptions {
            render: true,
            tuning,
            ..EngineOptions::default()
        },
        move |mut store| {
            store.set_resident_assets(ResidentAssets::default());
            SoftRenderer::new_with_tuning(store, tuning)
        },
    )
    .unwrap()
}

#[test]
fn the_auxiliary_store_evicts_decoded_assets_back_to_its_budget() {
    let fixture = Fixture::new();
    let mut engine = engine(&fixture.0);
    let path = yu_gfx::path::normalize(b"src", None, false).path;
    for index in 0..ASSETS {
        show(&engine, index, 1);
        engine.tick().unwrap();
        let size = engine
            .state
            .as_ref()
            .unwrap()
            .borrow()
            .layer_surface(&path)
            .map(|surface| surface.size());
        assert_eq!(
            size,
            Some(SizeU32 {
                width: SIDE,
                height: SIDE
            }),
            "frame {index} displays big{index}.bmp through the auxiliary loader"
        );
    }
    let (before_settle, budget) = engine.auxiliary_texture_bytes();
    assert_eq!(budget, 1024 * 1024, "the auxiliary budget is one MiB");
    assert!(
        before_settle > budget,
        "the asset shown on the last frame is still resident before the frame settles"
    );
    engine.tick().unwrap();
    engine.tick().unwrap();
    let (resident, _) = engine.auxiliary_texture_bytes();
    assert_eq!(
        resident, 0,
        "every decoded asset leaves the auxiliary store once the frame moves on"
    );
}
