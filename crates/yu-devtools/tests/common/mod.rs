use std::path::Path;
use std::path::PathBuf;

pub(crate) fn game_root(repo: &Path) -> PathBuf {
    let Some(path) = std::env::var_os("YU_SMOKE_GAME") else {
        return repo.join("game");
    };
    let path = repo.join(path);
    assert!(
        path.join("pac/bn.ypf").is_file(),
        "YU_SMOKE_GAME: missing pac/bn.ypf in {}",
        path.display()
    );
    path
}
