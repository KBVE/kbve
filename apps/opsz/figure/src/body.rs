//! What is under the clothes, and what stands in for the art where there is none: both are
//! painted here by rule, each piece in the same box as the one of the art that goes over it.

use glam::Vec2;

use crate::draw::*;

const SHADE: u8 = 7;
const SKIN: u8 = 8;
const CLOTH_SHADE: u8 = 12;
const CLOTH: u8 = 13;
const CLOTH_LIT: u8 = 14;

/// An outline: how far left and right it goes at each height, from the top.
type Outline = &'static [[f32; 3]];

const TORSO_FRONT: Outline = &[
    [229.0, 186.0, 206.0],
    [250.0, 184.0, 208.0],
    [264.0, 146.0, 252.0],
    [290.0, 150.0, 248.0],
    [318.0, 152.0, 246.0],
    [358.0, 164.0, 236.0],
    [396.0, 158.0, 242.0],
    [414.0, 155.0, 245.0],
];
const TORSO_SIDE: Outline = &[
    [117.0, 652.0, 674.0],
    [146.0, 650.0, 676.0],
    [162.0, 644.0, 700.0],
    [200.0, 640.0, 708.0],
    [250.0, 648.0, 700.0],
    [309.0, 645.0, 706.0],
];
const TORSO_BACK: Outline = &[
    [126.0, 904.0, 926.0],
    [146.0, 902.0, 928.0],
    [162.0, 866.0, 970.0],
    [190.0, 870.0, 966.0],
    [250.0, 884.0, 954.0],
    [306.0, 873.0, 963.0],
];
/// The same of a man, who is straighter from his arms down.
const MALE_FRONT: Outline = &[
    [229.0, 183.0, 209.0],
    [250.0, 181.0, 211.0],
    [264.0, 146.0, 252.0],
    [300.0, 149.0, 249.0],
    [340.0, 157.0, 242.0],
    [396.0, 162.0, 238.0],
    [414.0, 160.0, 240.0],
];
const MALE_SIDE: Outline = &[
    [117.0, 650.0, 676.0],
    [146.0, 648.0, 678.0],
    [162.0, 642.0, 702.0],
    [205.0, 640.0, 708.0],
    [260.0, 646.0, 704.0],
    [309.0, 646.0, 703.0],
];
const MALE_BACK: Outline = &[
    [126.0, 901.0, 929.0],
    [146.0, 899.0, 931.0],
    [162.0, 864.0, 972.0],
    [200.0, 868.0, 968.0],
    [250.0, 878.0, 960.0],
    [306.0, 880.0, 956.0],
];
const HIPS_FRONT_SHAPE: Outline = &[
    [421.0, 166.0, 248.0],
    [436.0, 156.0, 257.0],
    [470.0, 153.0, 260.0],
    [494.0, 172.0, 240.0],
];
const HIPS_SIDE_SHAPE: Outline = &[
    [333.0, 650.0, 700.0],
    [352.0, 642.0, 707.0],
    [385.0, 642.0, 707.0],
    [405.0, 656.0, 694.0],
];

/// A limb: points down its middle, and how thick it is there.
type Limb = &'static [[f32; 3]];

const UPPERARMS: [Limb; 2] = [
    &[
        [326.0, 250.0, 17.0],
        [331.0, 290.0, 15.0],
        [338.0, 354.0, 11.0],
    ],
    &[
        [76.0, 250.0, 17.0],
        [74.0, 290.0, 15.0],
        [68.0, 354.0, 11.0],
    ],
];
const FOREARMS: [Limb; 2] = [
    &[
        [338.0, 406.0, 11.0],
        [340.0, 430.0, 11.0],
        [342.0, 478.0, 7.0],
    ],
    &[[90.0, 406.0, 11.0], [88.0, 430.0, 11.0], [86.0, 478.0, 7.0]],
];
const HANDS: [Limb; 2] = [
    &[[352.0, 508.0, 7.0], [353.0, 520.0, 11.0]],
    &[[76.0, 508.0, 7.0], [75.0, 520.0, 11.0]],
];
const THIGHS: [Limb; 2] = [
    &[
        [266.0, 544.0, 26.0],
        [265.0, 590.0, 24.0],
        [262.0, 654.0, 16.0],
    ],
    &[
        [166.0, 544.0, 26.0],
        [164.0, 590.0, 24.0],
        [158.0, 654.0, 16.0],
    ],
];
const CALVES: [Limb; 2] = [
    &[
        [266.0, 700.0, 16.0],
        [269.0, 728.0, 18.0],
        [270.0, 804.0, 9.0],
    ],
    &[
        [162.0, 700.0, 16.0],
        [165.0, 728.0, 18.0],
        [166.0, 804.0, 9.0],
    ],
];
const FEET: [Limb; 2] = [
    &[
        [271.0, 837.0, 9.0],
        [268.0, 856.0, 11.0],
        [242.0, 861.0, 7.0],
    ],
    &[
        [167.0, 837.0, 9.0],
        [164.0, 856.0, 11.0],
        [132.0, 861.0, 7.0],
    ],
];
/// Where the legs of the shorts end.
const HEM: f32 = 596.0;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far across an outline a point is, from 0 on the left to 1, if it is within it.
fn across(outline: Outline, at: Vec2) -> Option<f32> {
    let pair = outline
        .windows(2)
        .find(|p| (p[0][0]..=p[1][0]).contains(&at.y))?;
    let t = smooth((at.y - pair[0][0]) / (pair[1][0] - pair[0][0]));
    let side = |i: usize| pair[0][i] + (pair[1][i] - pair[0][i]) * t;
    let part = (at.x - side(1)) / (side(2) - side(1));
    (0.0..=1.0).contains(&part).then_some(part)
}

/// How far to the right of a limb's middle a point is, as -1 to 1, if it is within it.
fn along(limb: Limb, at: Vec2) -> Option<f32> {
    limb.windows(2)
        .filter_map(|pair| {
            let [a, b] = [pair[0], pair[1]].map(|p| Vec2::new(p[0], p[1]));
            let t = ((at - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
            let thick = pair[0][2] + (pair[1][2] - pair[0][2]) * t;
            let off = at - a.lerp(b, t);
            (off.length() <= thick).then_some(off.x / thick)
        })
        .reduce(|a, b| if a.abs() < b.abs() { a } else { b })
}

/// A plain undershirt: below its neckline, and over the shoulders by its straps.
fn shirt(at: Vec2, middle: f32, neck: f32, arms: f32, low: f32) -> bool {
    let off = (at.x - middle).abs();
    let scoop = neck + low * (1.0 - smooth(off / 24.0));
    at.y > scoop && (off < 40.0 - 12.0 * smooth((arms - at.y) / 30.0))
}

fn paint(part: Part, color: u8) -> u8 {
    part as u8 * COLORS as u8 + color
}

fn lit(off: f32, far: bool, shade: u8, plain: u8) -> u8 {
    if far || off > 0.45 { shade } else { plain }
}

/// What is under the clothes at a point of the art.
pub fn bare(at: Vec2) -> u8 {
    under(at, [TORSO_FRONT, TORSO_SIDE, TORSO_BACK])
}

/// What is under a man's.
pub fn bare_male(at: Vec2) -> u8 {
    under(at, [MALE_FRONT, MALE_SIDE, MALE_BACK])
}

fn under(at: Vec2, [front, side, back]: [Outline; 3]) -> u8 {
    let skin = |off: f32, far: bool| paint(Part::Arm, lit(off, far, SHADE, SKIN));
    let cloth = |off: f32, far: bool| paint(Part::Arm, lit(off, far, CLOTH_SHADE, CLOTH));
    for (torso, middle, neck, arms, low) in [
        (front, 198.0, 262.0, 300.0, 22.0),
        (back, 917.0, 160.0, 196.0, 10.0),
    ] {
        if let Some(part) = across(torso, at) {
            let off = part * 2.0 - 1.0;
            return if shirt(at, middle, neck, arms, low) || at.y > arms {
                cloth(off * 0.75, false)
            } else {
                skin(off * 0.75, at.y < neck - 8.0)
            };
        }
    }
    if let Some(part) = across(side, at) {
        let off = part * 2.0 - 1.0;
        let strap = (at.x - 672.0).abs() < 11.0;
        return if at.y > 200.0 || (at.y > 160.0 && strap) {
            cloth(off * 0.75, false)
        } else {
            skin(off * 0.75, at.y < 152.0)
        };
    }
    for (hips, band) in [(HIPS_FRONT_SHAPE, 432.0), (HIPS_SIDE_SHAPE, 344.0)] {
        if let Some(part) = across(hips, at) {
            return if at.y < band {
                paint(Part::Arm, CLOTH_LIT)
            } else {
                cloth((part * 2.0 - 1.0) * 0.6, false)
            };
        }
    }
    for side in 0..2 {
        let far = side == 1;
        if let Some(off) = along(THIGHS[side], at) {
            return if at.y < HEM {
                cloth(off, far)
            } else {
                skin(off, far)
            };
        }
        for limb in [
            UPPERARMS[side],
            FOREARMS[side],
            HANDS[side],
            CALVES[side],
            FEET[side],
        ] {
            if let Some(off) = along(limb, at) {
                return skin(off, far);
            }
        }
    }
    0
}

/// Plain clothes, a head and a blade at a point of the art, for a copy of the game without it.
pub fn plain(at: Vec2) -> u8 {
    for (lit_eyes, top) in [(false, 13.0), (true, 117.0)] {
        let off = at - Vec2::new(194.0, top + 46.0);
        let hair = (off / Vec2::new(43.0, 46.0)).length() < 1.0
            || (off.x + 36.0).abs() < 7.0 && (0.0..56.0).contains(&off.y);
        let face = ((off - Vec2::new(-4.0, 8.0)) / Vec2::new(25.0, 31.0)).length() < 1.0;
        let eyes = (off.y - 2.0).abs() < 4.0 && ((off.x + 4.0).abs() - 13.0).abs() < 5.0;
        if face {
            return match (eyes, lit_eyes) {
                (true, true) => 9,
                (true, false) => 3,
                _ => lit(off.x / 30.0, false, 7, 8),
            };
        }
        if hair {
            return if off.y < 0.0 { 3 } else { 2 };
        }
    }
    if (701.0..717.0).contains(&at.y) && (438.0..750.0).contains(&at.x) {
        return match at.x {
            x if x > 702.0 => u8::from((705.0..713.0).contains(&at.y)),
            x if x > 686.0 => 1,
            _ => 10 + u8::from(at.y > 709.0),
        };
    }
    // The body, a little stouter.
    let worn = [Vec2::ZERO, Vec2::X * 5.0, Vec2::X * -5.0]
        .into_iter()
        .map(|off| bare(at + off))
        .find(|c| *c > 0)
        .unwrap_or(0);
    if worn == 0 {
        return 0;
    }
    let shade = matches!(worn % COLORS as u8, SHADE | CLOTH_SHADE);
    let arm = (397.0..533.0).contains(&at.y) && (at.x < 102.0 || at.x > 326.0);
    let neck = at.y < 258.0 && (184.0..210.0).contains(&at.x) || at.y < 150.0;
    if arm || neck {
        return bare(at) % COLORS as u8;
    }
    let trousers = at.y > 420.0 || (333.0..406.0).contains(&at.y) && at.x > 600.0;
    match (trousers, shade) {
        (true, true) => 1,
        (true, false) => 2,
        (false, true) => 4,
        (false, false) => 6,
    }
}
