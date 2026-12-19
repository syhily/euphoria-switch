use crate::matrix::Model;
use crate::matrix::SIZES;
use crate::matrix::Step::Render;
use crate::matrix::campaign;
use crate::matrix::generate_steps::generate;
use crate::matrix::generate_steps::minimize;
use crate::matrix::runner::Runner;

pub(super) fn run_seed(runner: &mut Runner, seed: u64) {
    let mut stats = campaign::Stats::default();
    if let Err(detail) = check_seed(runner, seed, &mut stats) {
        panic!("{detail}");
    }
}

pub(super) fn check_seed(runner: &mut Runner, seed: u64, stats: &mut campaign::Stats) -> Result<(), String> {
    let size = SIZES[(seed % 3) as usize];
    let steps = generate(seed, size);
    if let Err((index, err)) = runner.run(size, seed, &steps) {
        stats.record(&steps[..=index]);
        let minimal = minimize(steps[..=index].to_vec(), |trial| {
            let mut model = Model::new(size, seed);
            trial.iter().all(|&step| model.execute(step).is_some())
                && runner.run(size, seed, trial).is_err_and(|(_, other)| other == err)
        });
        let backend = if runner.gpu.is_some() { "gpu" } else { "soft" };
        let frame = 1 + steps[..index].iter().filter(|s| matches!(s, Render)).count();
        let detail = format!(
            "YU_MATRIX_SEED={seed} backend={backend} size={size:?} frame={frame} step={index} failure={err:?}\n{minimal:#?}"
        );
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/render-failures");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{backend}-{seed}.txt")), &detail).unwrap();
        return Err(detail);
    }
    stats.record(&steps);
    Ok(())
}
