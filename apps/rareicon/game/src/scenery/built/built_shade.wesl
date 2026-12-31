// How shaded a point on the ground is by what is built round it and the
// ground standing over it: thrown from whatever stands toward the sun, and
// darkened at the foot of a wall or a cliff. Every
// material over the ground binds the field at 20 and its view at 21; see
// `scenery::built::shade`. `TALLEST` is put in front of this.

struct ShadeView {
    at: vec4<f32>,
    thrown: vec4<f32>,
    near: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(20) var shade_field: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(21) var<uniform> shade_view: ShadeView;

// Up the throw toward the sun, each a quarter tile or less of ground at the
// longest a shadow is let lie.
const STEPS: i32 = 12;

// Off a wall, in tiles: the darker band at its foot, and the lighter past it.
const NEAR: f32 = 0.25;
const FAR: f32 = 0.5;

// Over a slope's own fall across a step, so a flight of stairs or a ramp does
// not shade itself; and what is built is anything standing over its own ground.
const RISE: f32 = 0.75;
const BUILT: f32 = 0.05;

// The top of whatever stands at `p`, and the ground's own height there.
fn read(p: vec2<f32>) -> vec2<f32> {
    let side = i32(shade_view.at.w);
    let texel = vec2<i32>(floor((p - shade_view.at.xy) * shade_view.at.z));
    let inside = texel.x >= 0 && texel.y >= 0 && texel.x < side && texel.y < side;
    let read = clamp(texel, vec2<i32>(0), vec2<i32>(max(side - 1, 0)));
    return select(vec2<f32>(0.0), textureLoad(shade_field, read, 0).rg * TALLEST, inside);
}

// Which habitat's lawn `p` is, as `iso::ground` lays it in the field's blue;
// less than nought off the field.
fn habitat(p: vec2<f32>) -> i32 {
    let side = i32(shade_view.at.w);
    let texel = vec2<i32>(floor((p - shade_view.at.xy) * shade_view.at.z));
    let inside = texel.x >= 0 && texel.y >= 0 && texel.x < side && texel.y < side;
    let read = clamp(texel, vec2<i32>(0), vec2<i32>(max(side - 1, 0)));
    return select(-1, i32(round(textureLoad(shade_field, read, 0).b * 255.0)), inside);
}

// How far what stands at `p` rises over `ground`, if it is a building or a
// cliff rather than the lie of the land; else nought.
fn over(p: vec2<f32>, ground: f32) -> f32 {
    let there = read(p);
    let stands = there.x - there.y > BUILT || there.y - ground > RISE;
    return select(0.0, there.x - ground, stands);
}

// The camera looks down the back of a drop that faces north or west: its
// face is turned away, and the ground at its foot -- with the band laid
// there -- hides behind the height in front, some five tiles of it a level.
// So the edge is lined on the side that shows, the top's own last stretch
// before the drop, or the top runs into the ground below it as one lawn.
//
// A darker line at the lip itself and a softer band behind it, the line well
// past a wall foot's shade: it stands for a whole face the camera cannot see.
const LIP: f32 = 0.3;
const LIP_SOFT: f32 = 0.75;
const LIP_INK: f32 = 1.8;
const LIP_SOFT_INK: f32 = 0.9;

// Whether `p` stands on top of a drop toward north or west within `reach`.
fn before_a_back_drop(p: vec2<f32>, ground: f32, reach: f32) -> bool {
    let north = ground - read(p + vec2<f32>(0.0, reach)).y;
    let west = ground - read(p - vec2<f32>(reach, 0.0)).y;
    return max(north, west) > RISE;
}

// The back lip's own outline: so close to the drop that the lawn's colour is
// darkened outright, past what a shade can lay.
const OUTLINE: f32 = 0.15;

fn on_a_back_edge(p: vec2<f32>) -> bool {
    return before_a_back_drop(p, read(p).y, OUTLINE);
}

// How dark the top lies at `p` toward its back lip, in shares of the foot's.
fn back_lip(p: vec2<f32>, ground: f32) -> f32 {
    let soft = select(0.0, LIP_SOFT_INK, before_a_back_drop(p, ground, LIP_SOFT));
    return select(soft, LIP_INK, before_a_back_drop(p, ground, LIP));
}

// `p` in world tiles. Nought under a building: its own floor is its own.
// Every read taken and none left early: with a `break` and early returns
// here, ground behind a building seen through came out unwritten, black.
fn at(p: vec2<f32>) -> f32 {
    let here = read(p);
    let ground = here.y;
    var thrown = 0.0;
    for (var k = 1; k <= STEPS; k += 1) {
        let up = shade_view.thrown.w * f32(k) / f32(STEPS);
        thrown = select(thrown, 1.0, over(p - shade_view.thrown.xy * up, ground) >= up);
    }
    let near_x = max(over(p + vec2<f32>(NEAR, 0.0), ground), over(p - vec2<f32>(NEAR, 0.0), ground));
    let near_y = max(over(p + vec2<f32>(0.0, NEAR), ground), over(p - vec2<f32>(0.0, NEAR), ground));
    let far_x = max(over(p + vec2<f32>(FAR, 0.0), ground), over(p - vec2<f32>(FAR, 0.0), ground));
    let far_y = max(over(p + vec2<f32>(0.0, FAR), ground), over(p - vec2<f32>(0.0, FAR), ground));
    let foot = select(select(0.0, 0.5, max(far_x, far_y) > 0.0), 1.0, max(near_x, near_y) > 0.0);
    let near = max(foot, back_lip(p, ground));
    let shade = min(max(thrown * shade_view.thrown.z, near * shade_view.near.x), 1.0);
    return select(shade, 0.0, here.x - ground > BUILT);
}
