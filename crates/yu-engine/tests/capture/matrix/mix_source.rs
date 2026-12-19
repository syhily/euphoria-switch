mod atlas;
mod cells;
mod nested;
mod screen_text;

use crate::matrix::Step;
use crate::matrix::affine;
use crate::matrix::blend;
use crate::matrix::region;
use crate::matrix::rng::Rng;
use crate::matrix::text;
use crate::matrix::transition;

pub(super) fn source_mix(rng: &mut Rng, size: (usize, usize)) -> Vec<Step> {
    let mut steps = Vec::new();
    region::generate(rng, size, &mut steps);
    let background = rng.next();
    screen_text::screen_text_mix(rng, size, &mut steps, background);
    atlas::atlas_mix(rng, size, &mut steps);
    cells::alpha_cell_mix(rng, size, &mut steps, background);
    nested::nested_mix(rng, size, &mut steps);
    blend::generate(rng, size, &mut steps);
    affine::generate(rng, size, &mut steps);
    text::generate(rng, size, &mut steps);
    transition::generate(rng, size, &mut steps);
    steps
}
