//! The dice a check is thrown on: a d20's twenty triangles or a d6's six
//! squares, tumbled while the outcome is out and landed on the face the
//! authority threw.
//!
//! Drawn on the CPU into a small image rather than as a mesh: the HUD has no
//! 3D camera of its own, and a few dozen polygons at this size are cheaper to
//! fill than a render target is to keep.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use rareicon_world::thievery::Roll;

use super::theme;
use super::widget::label;
use crate::GameSet;

/// The image's side, in pixels.
const SIDE: u32 = 96;

/// Seconds a landed die stays up.
const SHOWN_FOR: f32 = 2.5;

/// Seconds a landing rolls on for, from wherever the tumble left it.
const SETTLE: [f32; 2] = [0.45, 1.2];

/// Seconds the outcome's ink takes to come up, starting as the die is all
/// but still: shown sooner, the player watches a decided die drift in.
const REVEAL: f32 = 0.3;

/// The most a landed number may lie off upright, in radians: a little lets
/// the landing follow the spin, and it still reads.
const TILT: f32 = std::f32::consts::FRAC_PI_4;

/// How far from a face's rim its edge is inked, in units of its corner
/// distance.
const RIM: f32 = 0.075;

const BONE: [u8; 3] = [236, 226, 204];

/// The landed face's number, inked in as it settles by how the throw went:
/// the die keeps its bone throughout, so these are dark enough to read on it.
const TOOK: [u8; 3] = [40, 118, 56];
const MISSED: [u8; 3] = [164, 46, 36];
const TOP: [u8; 3] = [158, 108, 10];
const BOTTOM: [u8; 3] = [102, 13, 13];

/// How dark a face's number and rim are drawn against its shade.
const INKED: f32 = 0.45;

pub struct DicePlugin;

impl Plugin for DicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Die>()
            .add_systems(Startup, cast)
            .add_systems(Update, (raise, roll).chain().in_set(GameSet::Present));
    }
}

/// Which die a check is thrown on.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sides {
    #[default]
    Twenty,
    #[allow(dead_code, reason = "no check throws one yet")]
    Six,
}

impl Sides {
    fn solid(self) -> &'static Solid {
        match self {
            Sides::Twenty => &ICOSAHEDRON,
            Sides::Six => &CUBE,
        }
    }
}

/// The die: thrown, landed, or put away.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct Die {
    sides: Sides,
    thrown: Option<f32>,
    landed: Option<(Roll, f32, Landing)>,
}

impl Die {
    pub fn throw(&mut self, sides: Sides, now: f32) {
        self.sides = sides;
        self.thrown = Some(now);
        self.landed = None;
    }

    pub fn land(&mut self, roll: Roll, now: f32) {
        let thrown = *self.thrown.get_or_insert(now);
        let landing = Landing::plan(self.sides.solid(), roll.rolled, now - thrown);
        self.landed = Some((roll, now, landing));
    }

    pub fn put_away(&mut self) {
        *self = Die::default();
    }

    fn up(&self, now: f32) -> bool {
        match self.landed {
            Some((_, at, _)) => now - at < SHOWN_FOR,
            None => self.thrown.is_some(),
        }
    }
}

#[derive(Resource)]
struct Face(Handle<Image>);

#[derive(Component)]
struct Shown;

#[derive(Component)]
struct Caption;

fn cast(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let image = Image::new_fill(
        Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    commands.insert_resource(Face(images.add(image)));
}

fn raise(
    mut commands: Commands,
    time: Res<Time>,
    die: Res<Die>,
    face: Res<Face>,
    shown: Query<Entity, With<Shown>>,
) {
    let up = die.up(time.elapsed_secs());
    match (up, shown.single()) {
        (true, Err(_)) => {
            commands.spawn(panel(face.0.clone()));
        }
        (false, Ok(panel)) => commands.entity(panel).despawn(),
        _ => {}
    }
}

fn panel(image: Handle<Image>) -> impl Bundle {
    (
        Shown,
        super::widget::stage(),
        children![(
            super::widget::framed(Node {
                padding: UiRect::all(Val::Px(theme::PAD)),
                row_gap: Val::Px(theme::ROW_GAP),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            }),
            children![
                (
                    Node {
                        width: Val::Px(SIDE as f32),
                        height: Val::Px(SIDE as f32),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ImageNode::new(image),
                ),
                (Caption, label("", theme::TEXT, theme::INK)),
            ],
        )],
    )
}

fn roll(
    time: Res<Time>,
    die: Res<Die>,
    face: Res<Face>,
    mut images: ResMut<Assets<Image>>,
    mut painted: Local<Option<(Sides, Quat, Option<(u8, [u8; 3])>)>>,
    mut drawn: Local<Vec<u8>>,
    mut said: Local<String>,
    mut captions: Query<&mut Text, With<Caption>>,
) {
    let now = time.elapsed_secs();
    let Some(thrown) = die.thrown.filter(|_| die.up(now)) else {
        *painted = None;
        return;
    };
    let solid = die.sides.solid();
    said.clear();
    let (turned, landed) = match die.landed {
        None => (tumbled(now - thrown), None),
        Some((roll, at, landing)) => {
            let turned = landing.at(now - at);
            let top = solid.numbers.len() as u8;
            let outcome = match roll.rolled {
                rolled if rolled == top => TOP,
                1 => BOTTOM,
                rolled if rolled >= roll.needed => TOOK,
                _ => MISSED,
            };
            let ink = revealed(outcome, now - at, landing.secs);
            if now - at >= landing.secs {
                caption(roll, &mut said);
            }
            (turned, Some((roll.rolled, ink)))
        }
    };
    // Touching the image re-uploads it, so a die at rest is not touched, nor
    // one turned too little to move a pixel, as it is near the end of a landing.
    let pose = Some((die.sides, turned, landed));
    if *painted != pose {
        drawn.resize((SIDE * SIDE * 4) as usize, 0);
        solid.paint(turned, BONE, landed, &mut drawn);
        if images
            .get(&face.0)
            .and_then(|image| image.data.as_deref())
            .is_some_and(|data| data == drawn.as_slice())
        {
            *painted = pose;
        } else if let Some(mut image) = images.get_mut(&face.0)
            && let Some(data) = image.data.as_mut()
        {
            data.copy_from_slice(&drawn);
            *painted = pose;
        }
    }
    if let Ok(mut text) = captions.single_mut()
        && text.0 != *said
    {
        text.0.clone_from(&said);
    }
}

fn caption(roll: Roll, into: &mut String) {
    use std::fmt::Write as _;
    let _ = write!(into, "{} — needed {}", roll.rolled, roll.needed);
}

/// The landed number's ink `since` the die was told where to land: the
/// face's own ink until it is all but still, then easing to `outcome`.
fn revealed(outcome: [u8; 3], since: f32, settling: f32) -> [u8; 3] {
    let shown = ((since - settling * 0.8) / REVEAL).clamp(0.0, 1.0);
    let eased = shown * shown * (3.0 - 2.0 * shown);
    std::array::from_fn(|channel| {
        let from = f32::from(BONE[channel]) * INKED;
        (from + (f32::from(outcome[channel]) - from) * eased) as u8
    })
}

/// Spun on three axes at once, thrown hard and easing to a steady tumble
/// that keeps going until the throw is answered.
fn tumbled(secs: f32) -> Quat {
    let spun = 6.0 * secs + 4.0 * (1.0 - (-secs * 1.5).exp()) / 1.5;
    Quat::from_euler(EulerRot::XYZ, spun * 1.3, spun * 0.9, spun * 0.6)
}

/// How [`tumbled`] is turning `secs` in: its axis, scaled by radians a
/// second.
fn spinning(secs: f32) -> Vec3 {
    const STEP: f32 = 0.01;
    (tumbled(secs + STEP) * tumbled(secs).inverse()).to_scaled_axis() / STEP
}

/// How a die comes to rest from its tumble: a quintic through the turn's
/// axis-angle, leaving at the tumble's own axis and pace and easing into
/// rest on the rolled face.
///
/// Not every turn onto a face slows evenly along that curve: some brake,
/// swing round and speed up again. So the landing is planned once, as the
/// answer comes: how long it takes, how far off upright the number lies and
/// how many whole turns it adds are chosen for the pace that falls the most
/// evenly. A face lying the far side of the spin still tips over a little
/// quicker near the end, as a real one would.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Landing {
    from: Quat,
    carry: Vec3,
    reach: Vec3,
    secs: f32,
}

impl Landing {
    fn plan(solid: &Solid, rolled: u8, tumbled_for: f32) -> Landing {
        let from = tumbled(tumbled_for);
        let carry_for = spinning(tumbled_for);
        let upright = solid.landed(rolled);
        let mut best = (f32::MAX, None);
        for step in 0..=10 {
            let secs = SETTLE[0] + (SETTLE[1] - SETTLE[0]) * step as f32 / 10.0;
            let carry = carry_for * secs;
            for lean in -6..=6 {
                let tilt = TILT * lean as f32 / 6.0;
                let to = Quat::from_rotation_z(tilt) * upright;
                let (axis, mut angle) = (to * from.inverse()).to_axis_angle();
                if angle > std::f32::consts::PI {
                    angle -= TAU;
                }
                for turns in -2..=3 {
                    let landing = Landing {
                        from,
                        carry,
                        reach: axis * (angle + turns as f32 * TAU),
                        secs,
                    };
                    let off = landing.rises() * 10.0 + tilt.abs() * 0.5 + secs;
                    if off < best.0 {
                        best = (off, Some(landing));
                    }
                }
            }
        }
        best.1.expect("a landing is always found")
    }

    /// How much its pace climbs anywhere along the way, in radians a second.
    fn rises(&self) -> f32 {
        const SAMPLES: u32 = 16;
        let step = self.secs / SAMPLES as f32;
        let mut was = self.from;
        let mut last = f32::MAX;
        let mut rises = 0.0;
        for n in 1..=SAMPLES {
            let is = self.at(n as f32 * step);
            let pace = (is * was.inverse()).to_scaled_axis().length() / step;
            rises += (pace - last).max(0.0);
            (was, last) = (is, pace);
        }
        rises
    }

    /// The die `since` it was told where to land.
    fn at(&self, since: f32) -> Quat {
        let s = (since / self.secs).clamp(0.0, 1.0);
        let arrive = s.powi(3) * (10.0 - 15.0 * s + 6.0 * s * s);
        let leave = s - 6.0 * s.powi(3) + 8.0 * s.powi(4) - 3.0 * s.powi(5);
        Quat::from_scaled_axis(self.reach * arrive + self.carry * leave) * self.from
    }
}

/// A die's shape: unit corners, faces wound counter-clockwise from outside,
/// and what each face is marked with.
struct Solid {
    corners: &'static [Vec3],
    faces: &'static [&'static [usize]],
    /// Each face's number, opposite faces summing to one more than the most.
    numbers: &'static [u8],
    /// A face's corners in its own plane, in the faces' winding, laid so its
    /// mark reads upright. Weights against three corners survive the
    /// orthographic projection, so a pixel's weights find it here directly.
    set: &'static [Vec2],
    /// Whether a point in a face's own plane falls on that number's mark.
    marked: fn(u8, Vec2) -> bool,
}

static ICOSAHEDRON: Solid = Solid {
    corners: &[
        Vec3::new(-0.525_731_1, 0.850_650_8, 0.0),
        Vec3::new(0.525_731_1, 0.850_650_8, 0.0),
        Vec3::new(-0.525_731_1, -0.850_650_8, 0.0),
        Vec3::new(0.525_731_1, -0.850_650_8, 0.0),
        Vec3::new(0.0, -0.525_731_1, 0.850_650_8),
        Vec3::new(0.0, 0.525_731_1, 0.850_650_8),
        Vec3::new(0.0, -0.525_731_1, -0.850_650_8),
        Vec3::new(0.0, 0.525_731_1, -0.850_650_8),
        Vec3::new(0.850_650_8, 0.0, -0.525_731_1),
        Vec3::new(0.850_650_8, 0.0, 0.525_731_1),
        Vec3::new(-0.850_650_8, 0.0, -0.525_731_1),
        Vec3::new(-0.850_650_8, 0.0, 0.525_731_1),
    ],
    faces: &[
        &[0, 11, 5],
        &[0, 5, 1],
        &[0, 1, 7],
        &[0, 7, 10],
        &[0, 10, 11],
        &[1, 5, 9],
        &[5, 11, 4],
        &[11, 10, 2],
        &[10, 7, 6],
        &[7, 1, 8],
        &[3, 9, 4],
        &[3, 4, 2],
        &[3, 2, 6],
        &[3, 6, 8],
        &[3, 8, 9],
        &[4, 9, 5],
        &[2, 4, 11],
        &[6, 2, 10],
        &[8, 6, 7],
        &[9, 8, 1],
    ],
    numbers: &[
        20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 4, 3, 2, 1, 5, 9, 10, 6, 7, 8,
    ],
    set: &[
        Vec2::new(0.0, 1.0),
        Vec2::new(-0.866, -0.5),
        Vec2::new(0.866, -0.5),
    ],
    marked: inked,
};

const CORNER: f32 = 0.577_350_3;

static CUBE: Solid = Solid {
    corners: &[
        Vec3::new(-CORNER, -CORNER, -CORNER),
        Vec3::new(CORNER, -CORNER, -CORNER),
        Vec3::new(-CORNER, CORNER, -CORNER),
        Vec3::new(CORNER, CORNER, -CORNER),
        Vec3::new(-CORNER, -CORNER, CORNER),
        Vec3::new(CORNER, -CORNER, CORNER),
        Vec3::new(-CORNER, CORNER, CORNER),
        Vec3::new(CORNER, CORNER, CORNER),
    ],
    faces: &[
        &[1, 3, 7, 5],
        &[0, 4, 6, 2],
        &[2, 6, 7, 3],
        &[0, 1, 5, 4],
        &[4, 5, 7, 6],
        &[0, 2, 3, 1],
    ],
    numbers: &[1, 6, 2, 5, 3, 4],
    set: &[
        Vec2::new(-FRAC_1_SQRT_2, FRAC_1_SQRT_2),
        Vec2::new(-FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
        Vec2::new(FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
        Vec2::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2),
    ],
    marked: pips,
};

impl Solid {
    /// The face bearing `rolled` square to the viewer, its mark upright.
    fn landed(&self, rolled: u8) -> Quat {
        let face = self.numbers.iter().position(|n| *n == rolled).unwrap_or(0);
        let corners = &self.faces[face];
        let at = |index: usize| self.corners[corners[index]];
        let middle = corners
            .iter()
            .map(|corner| self.corners[*corner])
            .sum::<Vec3>()
            / corners.len() as f32;
        let square = Quat::from_rotation_arc(middle.normalize(), Vec3::Z);
        let [a, b, c] = weights(self.set[0], self.set[1], self.set[2], Vec2::Y);
        let up = square * (at(0) * a + at(1) * b + at(2) * c - middle);
        Quat::from_rotation_z(FRAC_PI_2 - up.y.atan2(up.x)) * square
    }

    /// Every face toward the viewer filled and lit, its rim inked, into
    /// `data` as RGBA rows, each face marked; `landed` is the number thrown
    /// and the ink it is marked in.
    fn paint(&self, turned: Quat, fill: [u8; 3], landed: Option<(u8, [u8; 3])>, data: &mut [u8]) {
        data.fill(0);
        let light = Vec3::new(-0.4, 0.6, 0.7).normalize();
        let half = SIDE as f32 / 2.0;
        let scale = half * 0.92;
        let onto = |at: Vec3| Vec2::new(half + at.x * scale, half - at.y * scale);
        for (corners, &number) in self.faces.iter().zip(self.numbers) {
            let turned = corners.iter().map(|corner| turned * self.corners[*corner]);
            let normal = turned.clone().sum::<Vec3>().normalize();
            if normal.z <= 0.0 {
                continue;
            }
            let lit = 0.35 + 0.65 * normal.dot(light).max(0.0);
            let shade = fill.map(|channel| (f32::from(channel) * lit) as u8);
            let ink = fill.map(|channel| (f32::from(channel) * lit * INKED) as u8);
            let lettering = match landed {
                Some((rolled, inked)) if rolled == number => inked,
                _ => ink,
            };
            let mut drawn = [Vec2::ZERO; 4];
            let mut corners = 0;
            for at in turned.map(onto) {
                drawn[corners] = at;
                corners += 1;
            }
            let drawn = &drawn[..corners];
            let (a, b, c) = (drawn[0], drawn[1], drawn[2]);
            if (b - a).perp_dot(c - a).abs() < f32::EPSILON {
                continue;
            }
            let (low, high) = drawn
                .iter()
                .fold((Vec2::MAX, Vec2::MIN), |(low, high), at| {
                    (low.min(*at), high.max(*at))
                });
            let low = low.max(Vec2::ZERO).floor();
            let high = high.min(Vec2::splat(SIDE as f32 - 1.0)).ceil();
            for y in low.y as u32..=high.y as u32 {
                for x in low.x as u32..=high.x as u32 {
                    let [wa, wb, wc] = weights(a, b, c, Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                    let set = self.set[0] * wa + self.set[1] * wb + self.set[2] * wc;
                    let Some(rim) = self.inside(set) else {
                        continue;
                    };
                    let [r, g, b] = if rim < RIM {
                        ink
                    } else if (self.marked)(number, set) {
                        lettering
                    } else {
                        shade
                    };
                    let index = ((y * SIDE + x) * 4) as usize;
                    data[index..index + 4].copy_from_slice(&[r, g, b, 255]);
                }
            }
        }
    }

    /// How far `at`, in a face's own plane, lies inside its rim, if it does.
    fn inside(&self, at: Vec2) -> Option<f32> {
        let mut nearest = f32::MAX;
        for (index, from) in self.set.iter().enumerate() {
            let to = self.set[(index + 1) % self.set.len()];
            let along = to - *from;
            let depth = along.perp_dot(at - *from) / along.length();
            if depth < 0.0 {
                return None;
            }
            nearest = nearest.min(depth);
        }
        Some(nearest)
    }
}

/// `at`'s weights against the triangle `a`, `b`, `c`; outside it, one goes
/// negative.
fn weights(a: Vec2, b: Vec2, c: Vec2, at: Vec2) -> [f32; 3] {
    let area = (b - a).perp_dot(c - a);
    [
        (c - b).perp_dot(at - b) / area,
        (a - c).perp_dot(at - c) / area,
        (b - a).perp_dot(at - a) / area,
    ]
}

/// Width of one glyph cell, in units of a face's corner distance.
const CELL: f32 = 0.1;

const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b001, 0b001],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// Whether `at` falls on a stroke of `number`. A 6 and a 9 are underlined,
/// since a tumbling face is read at any angle.
fn inked(number: u8, at: Vec2) -> bool {
    let digits: &[u8] = if number >= 10 {
        &[number / 10, number % 10]
    } else {
        &[number]
    };
    let columns = digits.len() as i32 * 4 - 1;
    let column = ((at.x + columns as f32 * CELL / 2.0) / CELL).floor() as i32;
    let row = ((2.5 * CELL - at.y) / CELL).floor() as i32;
    if column < 0 || column >= columns || column % 4 == 3 || !(0..7).contains(&row) {
        return false;
    }
    let (digit, bit) = (digits[(column / 4) as usize], column % 4);
    match row {
        5 => false,
        6 => matches!(number, 6 | 9),
        _ => DIGITS[digit as usize][row as usize] & (0b100 >> bit) != 0,
    }
}

/// Offset of a pip from a face's middle, and its radius.
const PIP_AT: f32 = 0.36;
const PIP: f32 = 0.13;

/// Whether `at` falls on one of `number`'s pips, laid as on a real die.
fn pips(number: u8, at: Vec2) -> bool {
    let (d, z) = (PIP_AT, 0.0);
    let laid: &[(f32, f32)] = match number {
        1 => &[(z, z)],
        2 => &[(-d, d), (d, -d)],
        3 => &[(-d, d), (z, z), (d, -d)],
        4 => &[(-d, d), (d, d), (-d, -d), (d, -d)],
        5 => &[(-d, d), (d, d), (z, z), (-d, -d), (d, -d)],
        _ => &[(-d, d), (d, d), (-d, z), (d, z), (-d, -d), (d, -d)],
    };
    laid.iter()
        .any(|&(x, y)| at.distance(Vec2::new(x, y)) < PIP)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn middle(solid: &Solid, face: &[usize]) -> Vec3 {
        face.iter()
            .map(|corner| solid.corners[*corner])
            .sum::<Vec3>()
            / face.len() as f32
    }

    #[test]
    fn each_solid_is_closed_with_every_edge_shared_by_two_faces() {
        for (solid, edges_count) in [(&ICOSAHEDRON, 30), (&CUBE, 12)] {
            let mut edges = std::collections::HashMap::<(usize, usize), u8>::new();
            for face in solid.faces {
                for (index, one) in face.iter().enumerate() {
                    let two = face[(index + 1) % face.len()];
                    *edges.entry((*one.min(&two), *one.max(&two))).or_default() += 1;
                }
                let normal = (solid.corners[face[1]] - solid.corners[face[0]])
                    .cross(solid.corners[face[2]] - solid.corners[face[0]]);
                assert!(normal.dot(middle(solid, face)) > 0.0, "wound from outside");
            }
            assert_eq!(edges.len(), edges_count);
            assert!(edges.values().all(|shared| *shared == 2));
            assert!(
                solid
                    .corners
                    .iter()
                    .all(|corner| (corner.length() - 1.0).abs() < 1e-5)
            );
        }
    }

    #[test]
    fn every_number_once_and_opposite_faces_sum_as_on_a_real_die() {
        for solid in [&ICOSAHEDRON, &CUBE] {
            let most = solid.numbers.len() as u8;
            let mut sorted = solid.numbers.to_vec();
            sorted.sort();
            assert_eq!(sorted, (1..=most).collect::<Vec<_>>());
            for (face, number) in solid.faces.iter().zip(solid.numbers) {
                let (_, opposite) = solid
                    .faces
                    .iter()
                    .zip(solid.numbers)
                    .find(|(other, _)| (middle(solid, other) + middle(solid, face)).length() < 1e-4)
                    .unwrap();
                assert_eq!(number + opposite, most + 1);
            }
        }
    }

    #[test]
    fn the_rolled_number_lands_facing_and_upright() {
        for solid in [&ICOSAHEDRON, &CUBE] {
            for rolled in 1..=solid.numbers.len() as u8 {
                let turned = solid.landed(rolled);
                let face = solid.faces[solid.numbers.iter().position(|n| *n == rolled).unwrap()];
                let facing = turned * middle(solid, face);
                assert!(facing.normalize().distance(Vec3::Z) < 1e-4);
                let [a, b, c] = weights(solid.set[0], solid.set[1], solid.set[2], Vec2::Y);
                let up = turned
                    * (solid.corners[face[0]] * a
                        + solid.corners[face[1]] * b
                        + solid.corners[face[2]] * c)
                    - facing;
                assert!(up.normalize().distance(Vec3::Y) < 1e-4);
            }
        }
    }

    #[test]
    fn a_landed_die_fills_the_middle_and_leaves_the_corners() {
        for solid in [&ICOSAHEDRON, &CUBE] {
            let mut data = vec![0; (SIDE * SIDE * 4) as usize];
            solid.paint(solid.landed(1), BONE, Some((1, TOOK)), &mut data);
            let middle = ((SIDE / 2 * SIDE + SIDE / 2) * 4) as usize;
            assert_eq!(data[middle + 3], 255);
            assert_eq!(data[3], 0, "a corner of the image is not die");
        }
    }

    #[test]
    fn a_number_is_inked_inside_its_face() {
        assert!(inked(18, Vec2::new(-0.2, 0.2)));
        assert!(!inked(18, Vec2::ZERO.with_y(0.6)));
        assert!(inked(9, Vec2::new(0.0, -0.4)));
        assert!(!inked(8, Vec2::new(0.0, -0.4)));
    }

    #[test]
    fn pips_sit_inside_the_square_and_odd_faces_have_a_middle_one() {
        for number in 1..=6 {
            assert_eq!(pips(number, Vec2::ZERO), number % 2 == 1);
            assert!(PIP_AT + PIP + RIM < FRAC_1_SQRT_2);
        }
        assert!(pips(6, Vec2::new(-PIP_AT, 0.0)));
        assert!(!pips(4, Vec2::new(-PIP_AT, 0.0)));
    }

    #[test]
    fn a_landing_carries_the_spin_on_slows_evenly_and_rests_on_the_rolled_face() {
        let frame = 1.0 / 60.0;
        let mut climbs = Vec::new();
        for solid in [&ICOSAHEDRON, &CUBE] {
            for tumbled_for in [0.4, 0.8, 1.5, 2.0, 4.0] {
                for rolled in 1..=solid.numbers.len() as u8 {
                    let landing = Landing::plan(solid, rolled, tumbled_for);
                    let turning = |at: f32| {
                        (landing.at(at + frame) * landing.at(at).inverse())
                            .to_scaled_axis()
                            .length()
                            / frame
                    };
                    let spin = spinning(tumbled_for).length();
                    let speeds: Vec<f32> = (0..(landing.secs / frame) as u32)
                        .map(|n| turning(n as f32 * frame))
                        .collect();
                    let why = format!("{tumbled_for} {rolled}: {speeds:.1?}");
                    assert!(
                        (speeds[0] - spin).abs() < spin * 0.1 + 0.3,
                        "left off pace, {why}"
                    );
                    let climbed: f32 = speeds
                        .windows(2)
                        .map(|pair| (pair[1] - pair[0]).max(0.0))
                        .sum();
                    assert!(climbed < 1.6, "sped up again by {climbed}, {why}");
                    climbs.push(climbed);
                    let face =
                        solid.faces[solid.numbers.iter().position(|n| *n == rolled).unwrap()];
                    let rest = landing.at(landing.secs);
                    let middle = face
                        .iter()
                        .map(|corner| rest * solid.corners[*corner])
                        .sum::<Vec3>();
                    assert!(
                        middle.normalize().distance(Vec3::Z) < 1e-3,
                        "face away, {why}"
                    );
                    assert!(
                        rest.angle_between(solid.landed(rolled)) <= TILT + 1e-3,
                        "tipped over, {why}"
                    );
                    assert!(turning(landing.secs) < 0.05);
                }
            }
        }
        let climbing = climbs.iter().filter(|climbed| **climbed > 0.5).count();
        assert!(
            climbing * 8 <= climbs.len(),
            "{climbing} of {} landings speed up",
            climbs.len()
        );
    }

    #[test]
    fn a_die_stays_up_for_a_while_after_it_lands() {
        let mut die = Die::default();
        assert!(!die.up(0.0));
        die.throw(Sides::Six, 1.0);
        assert!(die.up(50.0));
        die.land(
            Roll {
                rolled: 5,
                needed: 4,
            },
            2.0,
        );
        assert!(die.up(2.0 + SHOWN_FOR - 0.1));
        assert!(!die.up(2.0 + SHOWN_FOR));
    }
}
