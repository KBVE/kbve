// Where water stands on what lies flat (`soak.wesl`, `falling.wesl`): along
// the deck's seams first, then out over its low spots the longer it rains.

// Metres a side of the deck's tiles, and where their seams cross.
const TILE: f32 = 0.6;
const SEAMS: vec2<f32> = vec2(-0.07, 0.06);
// Metres after which a pattern on the world repeats (`planet::TILE`).
const REPEATS: f32 = 4096.0;

fn hash(p: vec2<f32>) -> vec2<f32> {
    var q = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yz) * q.zy);
}

// Smooth noise over cells `side` metres wide, a whole share of REPEATS.
fn noise(p: vec2<f32>, side: f32) -> f32 {
    let many = REPEATS / side;
    let i = floor(p / side);
    let f = fract(p / side);
    let u = f * f * (3.0 - 2.0 * f);
    let wrap = vec2(many);
    let a = hash((i + wrap) % wrap).x;
    let b = hash((i + vec2(1.0, 0.0) + wrap) % wrap).x;
    let c = hash((i + vec2(0.0, 1.0) + wrap) % wrap).x;
    let d = hash((i + vec2(1.0, 1.0) + wrap) % wrap).x;
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// How low the ground lies at `on` (the world's pattern place), 0 to 1, and
// how low it must lie for water to stand with `pools` of it come.
fn low(on: vec2<f32>) -> f32 {
    return noise(on, 4.0) * 0.7 + noise(on + 11.0, 1.0) * 0.3;
}

// Over the lowest ground at first, so puddles start as nothing and spread.
fn fills(pools: f32) -> f32 {
    return mix(0.95, 0.615, pools);
}

// How deep water stands at `on`, 0 to 1: patches a few tiles across, over a
// fifth of the ground once it has rained long.
fn pooled(on: vec2<f32>, pools: f32) -> f32 {
    if pools <= 0.0 {
        return 0.0;
    }
    let level = fills(pools);
    return smoothstep(level - 0.025, level + 0.035, low(on)) * smoothstep(0.0, 0.4, pools);
}

// How soaked the ground is about and under each puddle at `on`, 0 to 1.
fn rimmed(on: vec2<f32>, pools: f32) -> f32 {
    if pools <= 0.0 {
        return 0.0;
    }
    let level = fills(pools);
    return smoothstep(level - 0.09, level, low(on));
}

// How much of a film stands in the seams at `on`: only in some, by the
// puddles and in the low spots.
fn seamed(on: vec2<f32>, pools: f32) -> f32 {
    if pools <= 0.0 {
        return 0.0;
    }
    let edge = abs(fract((on - SEAMS) / TILE + 0.5) - 0.5) * TILE;
    let seam = 1.0 - smoothstep(0.01, 0.03, min(edge.x, edge.y));
    let near = smoothstep(fills(pools) - 0.12, fills(pools) - 0.02, low(on));
    let some = smoothstep(0.45, 0.65, noise(on + 37.0, 2.0));
    return seam * near * some * smoothstep(0.0, 0.3, pools);
}
