// Twin of `wind::strength_at`, pinned by a test in wind.rs. Rebuilt here from
// `globals.time` so no material is rewritten every frame as the wind changes.


const TAU: f32 = 6.2831855;
const MIDDLING: f32 = 0.55;
const WANDER: f32 = 0.45;
const SETTLED: f32 = 47.0;
const GUSTING: f32 = 11.0;
const SETTLED_SHARE: f32 = 0.67;
const GUSTING_SHARE: f32 = 0.33;
const PREVAILING: f32 = -0.62;
const VEER: f32 = 0.55;
const VEERING: f32 = 83.0;

fn strength(clock: f32) -> f32 {
    let slow = sin(clock * TAU / SETTLED);
    let quick = sin(clock * TAU / GUSTING);
    let swing = slow * SETTLED_SHARE + quick * GUSTING_SHARE;
    return clamp(MIDDLING + swing * WANDER, 0.0, 1.0);
}

// Twin of `wind::heading_at`: a unit vector, east and north.
fn heading(clock: f32) -> vec2<f32> {
    let veer = sin(clock * TAU / VEERING) * VEER;
    let angle = PREVAILING + veer;
    return vec2<f32>(cos(angle), sin(angle));
}
