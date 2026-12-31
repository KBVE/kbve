// Twin of `cloth.rs`, pinned by a test there. A cloth moves in held poses, a
// few a second: moved every frame, its nearest-filtered pixels swim.


const SPREAD_X: u32 = 0x9E3779B1u;
const SPREAD_Y: u32 = 0x85EBCA77u;
const MIX: u32 = 0x2C1B3C6Du;

// Integer, not a sine hash: the GPU's sine of a large argument is not the
// CPU's, and a cloth the sim also drives would then beat out of step.
fn offset_at(at: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(at.x) * SPREAD_X) ^ (bitcast<u32>(at.y) * SPREAD_Y);
    h = (h ^ (h >> 15u)) * MIX;
    h = h ^ (h >> 12u);
    return f32(h >> 8u) / 16777216.0;
}

// Offset by a share of a beat so neighbours do not all change on one frame,
// which reads as the whole screen popping.
fn held(clock: f32, rate: f32, offset: f32) -> f32 {
    return (floor(clock * rate + offset) - offset) / rate;
}
