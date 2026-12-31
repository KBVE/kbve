// The shade a building lays on the ground, handed to the shown pass in the
// canvas alpha: one step down from one a level, every level short of where
// the kit's standing begins, so whatever is blended over the ground after it
// -- a figure's shadow, a tuft's -- lifts the alpha back toward one and takes
// the building's shade away under its own rather than doubling it. `TILE` is
// put in front of this; see `scenery::built::shade`.

import rareicon::clouds::bayer;

const STEP: f32 = 1.0 / 255.0;
const LEVELS: f32 = 10.0;

// `shade` in `levels` steps, the step between dithered on the world's pixels
// so it holds still under a walker.
fn dithered(shade: f32, ground: vec2<f32>, levels: f32) -> f32 {
    let v = clamp(shade, 0.0, 1.0) * levels;
    let band = floor(v);
    return min(band + select(0.0, 1.0, bayer(floor(ground * TILE)) < v - band), levels) / levels;
}

fn alpha(shade: f32, ground: vec2<f32>) -> f32 {
    return 1.0 - dithered(shade, ground, LEVELS) * LEVELS * STEP;
}

fn decoded(alpha: f32) -> f32 {
    return clamp((1.0 - alpha) / (LEVELS * STEP), 0.0, 1.0);
}
