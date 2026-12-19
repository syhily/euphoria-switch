use crate::matrix::campaign::run;

#[test]
#[ignore = "explicitly select quick, incremental, deep or release with YU_MATRIX_TIER"]
fn explore() {
    if let Ok(tier) = std::env::var("YU_MATRIX_TIER") {
        run(&tier);
    } else {
        run("quick");
    }
}
