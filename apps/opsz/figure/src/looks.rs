//! Which pieces someone is put together from, in what order, and their colours.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, PI};

use glam::{Vec2, Vec3};

use crate::draw::*;
use crate::head::{HAIR_LIT, Head, MIDDLE};
use crate::rig::{ARMS, Bone, LEGS, Pose};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Operative,
    Zombie,
}

impl Look {
    pub const ALL: [Look; 2] = [Look::Operative, Look::Zombie];
}

/// The art's own colours, from nothing on, and then three for the plain cloth under clothes.
const ART: [u32; 15] = [
    0, 0x32163e, 0x432151, 0x73265f, 0xab1d63, 0xd1497d, 0xfa2a7b, 0xea94cb, 0xffc9e0, 0xffffff,
    0x42a2ff, 0x48d6ff, 0x4b4f63, 0x666c84, 0x8b92aa,
];

/// A scheme: for each part, the colours that are not as the art has them.
type Scheme = [&'static [(usize, u32)]; PARTS];

const SICK: [(usize, u32); 2] = [(7, 0x6f8f5e), (8, 0xa3bd7f)];
const ASHEN: [(usize, u32); 2] = [(7, 0x7c8798), (8, 0xb0bcc4)];

/// The first three are for the living and the last three for the dead.
pub const SCHEMES: [Scheme; 6] = [
    [&[], &[], &[], &[], &[]],
    [
        &[(2, 0x3a2a20), (3, 0x6b4630), (1, 0x2a1c18)],
        &[
            (4, 0x1565a0),
            (5, 0x6cc4ee),
            (6, 0x1f9be0),
            (10, 0xffa62e),
            (11, 0xffd35c),
        ],
        &[],
        &[(1, 0x1b2340), (2, 0x2a3560), (10, 0xffa62e), (11, 0xffd35c)],
        &[(10, 0xffa62e), (11, 0xffd35c)],
    ],
    [
        &[
            (2, 0x1f1a24),
            (3, 0x3a3040),
            (1, 0x17131b),
            (7, 0x9a5f45),
            (8, 0xc98a63),
        ],
        &[
            (4, 0xb5720f),
            (5, 0xffe08a),
            (6, 0xf7b52c),
            (7, 0x9a5f45),
            (8, 0xc98a63),
        ],
        &[(7, 0x9a5f45), (8, 0xc98a63)],
        &[(1, 0x22301f), (2, 0x354a30)],
        &[],
    ],
    [
        &[
            (1, 0x241c22),
            (2, 0x33282e),
            (3, 0x4d3c40),
            (7, 0x6f8f5e),
            (8, 0xa3bd7f),
            (9, 0xffe04a),
        ],
        &[
            (1, 0x2b2530),
            (2, 0x3b3340),
            (4, 0x5d4a52),
            (5, 0x8d3038),
            (6, 0x8a7076),
            (7, 0x6f8f5e),
            (8, 0xa3bd7f),
            (10, 0x8d3038),
            (11, 0xa83a3c),
        ],
        &SICK,
        &[(1, 0x252a38), (2, 0x343c50), (10, 0x8d3038), (11, 0x8d3038)],
        &[],
    ],
    [
        &[
            (1, 0x2b2018),
            (2, 0x46341f),
            (3, 0x6a5030),
            (7, 0x7c8798),
            (8, 0xb0bcc4),
            (9, 0xffe04a),
        ],
        &[
            (1, 0x22282c),
            (2, 0x30393f),
            (4, 0x3f5a66),
            (5, 0x8d3038),
            (6, 0x5f8291),
            (7, 0x7c8798),
            (8, 0xb0bcc4),
            (10, 0x8d3038),
            (11, 0xa83a3c),
        ],
        &ASHEN,
        &[(1, 0x33291f), (2, 0x4a3c2c), (10, 0x8d3038), (11, 0x8d3038)],
        &[],
    ],
    [
        &[
            (1, 0x1c1c20),
            (2, 0x2b2b30),
            (3, 0x45454c),
            (7, 0x6f8f5e),
            (8, 0xa3bd7f),
            (9, 0xffe04a),
        ],
        &[
            (1, 0x2a1d18),
            (2, 0x3a2a22),
            (4, 0x7d4526),
            (5, 0x8d1f28),
            (6, 0xb06a38),
            (7, 0x6f8f5e),
            (8, 0xa3bd7f),
            (10, 0x8d1f28),
            (11, 0xa83a3c),
        ],
        &SICK,
        &[(1, 0x22262a), (2, 0x343a3f), (10, 0x8d1f28), (11, 0x8d1f28)],
        &[],
    ],
];

/// A colour, a part of the way to white.
fn lighter(rgb: u32, part: u32) -> u32 {
    [16, 8, 0].iter().fold(0, |all, at| {
        let light = (rgb >> at) & 255;
        all | (light + (255 - light) / part) << at
    })
}

/// Every scheme, a row each, as RGBA: the colours of each part in turn.
pub fn palette() -> Vec<u8> {
    let mut out = Vec::new();
    for scheme in SCHEMES {
        for (i, part) in scheme.into_iter().enumerate() {
            for color in 0..COLORS {
                let own = part.iter().find(|(c, _)| *c == color).map(|(_, rgb)| *rgb);
                let mut rgb = own.or(ART.get(color).copied()).unwrap_or(0);
                // The air a blade went through is paler than the blade.
                if i == Part::Gear as usize && (AIR..AIR + 3).contains(&(color as u8)) {
                    let blade = part
                        .iter()
                        .find(|(c, _)| *c == 11)
                        .map_or(ART[11], |(_, rgb)| *rgb);
                    rgb = [blade, lighter(blade, 2), lighter(blade, 1)][color - AIR as usize];
                }
                // Hair in the light is that of its own colour.
                if i == Part::Head as usize && color == HAIR_LIT as usize {
                    let hair = part
                        .iter()
                        .find(|(c, _)| *c == 3)
                        .map_or(ART[3], |(_, rgb)| *rgb);
                    rgb = lighter(hair, 5);
                }
                out.extend_from_slice(&rgb.to_be_bytes()[1..]);
                out.push(255);
            }
        }
    }
    out
}

/// How far down a foot slopes from its ankle to its ball when it stands flat.
const SOLE: f32 = 0.54;
/// How much to its side a foot is seen for it to be as painted, as a sine, and how far its toes are
/// from its heel.
const ASLANT: f32 = 0.8;
const TOES_LONG: f32 = 7.5;
/// How far an ankle is above the ball of a foot that is flat on the ground.
const ANKLE: f32 = 0.085;
/// How near to upright a head is to be shown as quite so, as a cosine.
const UPRIGHT: f32 = 0.96;

/// What the skeleton says of a bone: the way it points on screen, and how much of its length
/// is seen, against one that hangs straight down.
fn aim(camera: &Camera, a: Vec3, b: Vec3, least: f32) -> (Vec2, f32) {
    let seen = camera.see(b) - camera.see(a);
    let full = a.distance(b) * SCALE * TILT.cos();
    (
        seen.try_normalize().unwrap_or(Vec2::Y),
        (seen.length() / full.max(0.01)).hypot(least).min(1.0),
    )
}

/// The pieces for a way of facing, and whether they are turned over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    side: Side,
    over: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Front,
    Flank,
    Back,
}

/// How much further round than where the view changes one has to go for it to change back.
const KEEP: f32 = 0.09;

impl View {
    fn of(facing: f32) -> Self {
        let side = if facing.abs() < FRAC_PI_3 {
            Side::Front
        } else if facing.abs() < 2.0 * FRAC_PI_3 {
            Side::Flank
        } else {
            Side::Back
        };
        // The art faces left.
        Self {
            side,
            over: facing > 0.0,
        }
    }

    /// The view of someone who turned to `yaw`, and was seen so before.
    pub fn after(was: Option<Self>, yaw: f32) -> Self {
        let facing = Camera::new(yaw).facing;
        was.filter(|was| [-KEEP, KEEP].iter().any(|d| Self::of(facing + d) == *was))
            .unwrap_or(Self::of(facing))
    }

    pub(crate) fn trunk(self) -> &'static Trunk {
        match self.side {
            Side::Front => &FRONT,
            Side::Flank => &SIDE,
            Side::Back => &BACK,
        }
    }

    /// The breadth of its coat and hips, which meet those of the next view where one becomes the other.
    fn wide(self, turned: f32) -> (f32, f32) {
        let slant = |from: f32| smooth((from - FLAT) / (FRAC_PI_3 - FLAT));
        match self.side {
            Side::Front => (1.0 - 0.15 * slant(turned), 1.0 - 0.2 * slant(turned)),
            Side::Back => (
                1.0 - 0.15 * slant(PI - turned),
                1.0 - 0.2 * slant(PI - turned),
            ),
            Side::Flank => {
                let slant = smooth((turned - FRAC_PI_2).abs() / (FRAC_PI_2 - FRAC_PI_3));
                (1.0 + 0.18 * slant, 1.0 + 0.25 * slant)
            }
        }
    }
}

/// How long a blade is, in metres.
pub const BLADE: f32 = 0.75;
/// How far from straight on a view is as it was painted.
const FLAT: f32 = 0.52;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A joint of the trunk, which goes from its place in one view to that in the next as the body turns.
fn joint(turned: f32, of: impl Fn(&Trunk) -> Vec2) -> Vec2 {
    let (view, from) = if turned < FRAC_PI_2 {
        (&FRONT, turned)
    } else {
        (&BACK, PI - turned)
    };
    of(view).lerp(of(&SIDE), smooth((from - FLAT) / (FRAC_PI_2 - FLAT)))
}

/// What someone has on. Under it is what they always have on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wear {
    pub coat: bool,
    pub trousers: bool,
    pub boots: bool,
    pub blade: bool,
}

impl Wear {
    pub const ALL: Wear = Wear {
        coat: true,
        trousers: true,
        boots: true,
        blade: true,
    };
    pub const NONE: Wear = Wear {
        coat: false,
        trousers: false,
        boots: false,
        blade: false,
    };
}

/// The shape of a body, against the one the art was painted for. Face and legs are everyone's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Build {
    /// How broad the chest is, and how thick the arms.
    pub chest: f32,
    pub arms: f32,
    /// With a man's trunk and short hair.
    pub male: bool,
}

impl Build {
    pub const FEMALE: Build = Build {
        chest: 1.0,
        arms: 1.0,
        male: false,
    };
    pub const MALE: Build = Build {
        chest: 1.13,
        arms: 1.12,
        male: true,
    };
}

/// How the legs go: the way they face, which in a blow is not the way the body does, and which of
/// them is painted as the near one.
#[derive(Clone, Copy, Debug)]
pub struct Tread {
    pub yaw: f32,
    pub left_near: bool,
    /// Whether the toes point to the right.
    pub over: bool,
}

/// How far round legs go past where the other is the nearer before they are painted so, as a sine.
/// Any less, and they would change places with each turn of a fight.
const SWAPS: f32 = 0.55;
/// The same, for the toes to point the other way.
const TOES: f32 = 0.15;

impl Tread {
    /// The tread of legs that turned to `yaw`, and were painted so before.
    pub fn after(was: Option<Self>, yaw: f32) -> Self {
        let facing = Camera::new(yaw).facing;
        let left_near = match was {
            Some(was) if facing.sin().abs() < SWAPS => was.left_near,
            _ => facing <= 0.0,
        };
        let over = match was {
            Some(was) if facing.sin().abs() < TOES => was.over,
            _ => facing > 0.0,
        };
        Self {
            yaw,
            left_near,
            over,
        }
    }
}

/// Everything there is to know of someone to draw them.
pub struct Stance {
    pub look: Look,
    pub pose: Pose,
    pub yaw: f32,
    /// Which way the head has turned.
    pub gaze: f32,
    /// What the eyes and the hair are about.
    pub face: Head,
    /// Whether their eyes glow.
    pub lit: bool,
    pub wear: Wear,
    pub build: Build,
    pub view: View,
    pub tread: Tread,
}

impl Stance {
    pub fn new(look: Look, pose: Pose, yaw: f32) -> Self {
        Self {
            look,
            pose,
            yaw,
            gaze: yaw,
            face: Head::default(),
            lit: false,
            wear: Wear {
                blade: false,
                ..Wear::ALL
            },
            build: Build::FEMALE,
            view: View::after(None, yaw),
            tread: Tread::after(None, yaw),
        }
    }
}

/// Someone as they are seen.
///
/// The art has the say in every size and joint, and the skeleton only in which way each
/// piece points. So whoever stands still is the art as it was painted, put together.
pub fn dress(stance: &Stance) -> Cell {
    let mut cell = Cell::default();
    for (_, piece, lay) in &arrange(stance) {
        cell.lay(piece, lay);
    }
    cell
}

/// The pieces of someone as they are laid, the furthest first.
pub(crate) fn arrange(stance: &Stance) -> Vec<(f32, Piece, Lay)> {
    use Bone::*;
    let Stance {
        look,
        pose: p,
        yaw,
        gaze,
        face,
        lit,
        wear,
        build,
        view,
        tread,
    } = stance;
    let camera = Camera::new(*yaw);
    let turned = camera.facing.abs();
    let (trunk, over) = (view.trunk(), view.over);
    let behind = view.side == Side::Back;
    let wide = view.wide(turned);
    let lay = |root: Vec2, (along, long): (Vec2, f32), worn: bool| Lay {
        bare: !worn,
        male: build.male,
        ..Lay::new(root, along, long, over)
    };
    let broad = |lay: Lay, wide: f32| Lay { wide, ..lay };
    let mut pieces: Vec<(f32, Piece, Lay)> = Vec::with_capacity(18);

    let middle = (p[ThighL] + p[ThighR]) / 2.0;
    let mid = camera.depth(middle);
    let spine = aim(&camera, middle, p[Neck], 0.5);
    let hips = lay(
        camera.see(middle),
        ((spine.0 + Vec2::NEG_Y).normalize_or(spine.0), 1.0),
        wear.trousers,
    );
    let coat = lay(trunk.hips.place(&hips, trunk.hips.tip), spine, wear.coat);
    pieces.push((mid + 0.04, trunk.hips, broad(hips, wide.1)));
    pieces.push((mid + 0.09, trunk.coat, broad(coat, wide.0 * build.chest)));

    // The living keep their heads up and their eyes ahead.
    let level = if *look == Look::Zombie { 0.0 } else { 1.5 };
    let nod = aim(&camera, p[Head], p[Crown], 1.0).0;
    let mut head = lay(
        coat.put(joint(turned, |t| t.coat.off(t.coat.tip))),
        (
            (spine.0 * 0.5 + nod * 0.5 + Vec2::NEG_Y * level).normalize_or(Vec2::NEG_Y),
            1.0,
        ),
        true,
    );
    head.over = false;
    head.head = Some(crate::head::Head {
        facing: Camera::new(*gaze).facing,
        lit: *lit || *look == Look::Zombie,
        short: build.male,
        dead: *look == Look::Zombie,
        ..*face
    });
    // Hung forward and seen from behind, a head is beyond the shoulders.
    let hung = behind && camera.depth(p[Head]) < camera.depth(p[Spine1]) - 0.12;
    pieces.push((mid + if hung { 0.05 } else { 0.2 }, HEAD, head));

    // Facing left, the left side is the near one. The hips may twist the other way, but the art does not.
    let left_near = !over;
    for (i, [_, upper, lower, hand]) in ARMS.into_iter().enumerate() {
        let far = usize::from((i == 0) != left_near);
        let depth = |at: Vec3| camera.depth(at) + if far == 1 { -0.03 } else { 0.03 };
        let sleeve = lay(
            // Arms hang further out from a broader chest.
            coat.put(joint(turned, |t| t.coat.off(t.shoulders[far])) * Vec2::new(1.0, build.chest)),
            aim(&camera, p[upper], p[lower], 0.2),
            wear.coat,
        );
        let sleeve = broad(sleeve, build.arms);
        let elbow = UPPERARM[far].place(&sleeve, UPPERARM[far].tip);
        let fore = broad(
            lay(elbow, aim(&camera, p[lower], p[hand], 0.2), true),
            build.arms,
        );
        let blade = (hand == HandR && wear.blade).then(|| aim(&camera, p[HandR], p[Blade], 0.25));
        // A fist goes round a hilt, as far as a wrist lets it, and not along it.
        let along = blade.map_or(fore.along, |(way, _)| {
            (fore.along - way * way.dot(fore.along) * 0.75).normalize_or(fore.along)
        });
        let wrist = lay(
            FOREARM[far].place(&fore, FOREARM[far].tip),
            (along, 1.0),
            true,
        );
        let wrist = broad(wrist, build.arms);
        let fold = depth((p[lower] + p[hand]) / 2.0);
        pieces.push((fold, FOREARM[far], fore));
        pieces.push((fold + 0.01, HAND[far], wrist));
        pieces.push((
            depth((p[upper] + p[lower]) / 2.0).max(fold + 0.02),
            UPPERARM[far],
            sleeve,
        ));
        if let Some(blade) = blade {
            let grip = wrist.root.lerp(HAND[far].place(&wrist, HAND[far].tip), 0.6);
            // It goes before the body or behind it by where it passes the spine, and not by its hilt.
            let way = (p[Blade] - p[HandR]).normalize_or(Vec3::Z) * BLADE;
            let passes = (0..=8)
                .map(|i| p[HandR] + way * i as f32 / 8.0)
                .min_by(|a, b| {
                    let off = |at: &Vec3| {
                        let (foot, top) = (camera.see(middle), camera.see(p[Neck]));
                        let up = ((camera.see(*at) - foot).dot(top - foot)
                            / (top - foot).length_squared().max(1.0))
                        .clamp(0.0, 1.0);
                        camera.see(*at).distance(foot.lerp(top, up))
                    };
                    off(a).total_cmp(&off(b))
                })
                .unwrap_or(p[HandR]);
            let trunk = (middle + p[Neck]) / 2.0;
            let order = if camera.depth(passes) > camera.depth(trunk) {
                (fold + 0.005).max(mid + 0.1)
            } else {
                (fold + 0.005).min(mid - 0.25)
            };
            pieces.push((order, SWORD, lay(grip, blade, true)));
        }
    }

    let sideways = Camera::new(tread.yaw).facing.sin().abs();
    let (mut slip, mut weight) = (Vec2::ZERO, 0.0);
    let mut legs = Vec::with_capacity(2);
    for (i, [thigh, calf, foot, ball]) in LEGS.into_iter().enumerate() {
        let far = usize::from((i == 0) != left_near);
        // The painted legs are not alike, so each keeps to its own.
        let own = usize::from((i == 0) != tread.left_near);
        // Legs pass one before the other by which is the near one, and not by which foot is ahead.
        let depth = mid - 0.1 - 0.1 * own as f32;
        let upper = lay(
            hips.put(joint(turned, |t| t.hips.off(t.thighs[far]))),
            aim(&camera, p[thigh], p[calf], 0.25),
            wear.trousers,
        );
        let lower = lay(
            THIGH[own].place(&upper, THIGH[own].tip),
            aim(&camera, p[calf], p[foot], 0.25),
            wear.trousers,
        );
        // The boot is painted from its side, flat on the ground, and tips as the heel comes up.
        let sole = p[foot] - p[ball];
        let tip = sole.y.atan2(sole.with_y(0.0).length()) - SOLE;
        // A foot left behind trails from its shin, more than it does in life, or it looks like a hook.
        let shin = p[calf] - p[foot];
        let behind = smooth((p[thigh].z - p[foot].z) / 0.3);
        let trail = (shin.z.atan2(shin.y) - 0.35).max(0.0) * 1.2 * behind;
        let tip = tip.max(trail);
        let tip =
            Vec2::from_angle(if tread.over { tip } else { -tip } * (sideways * 1.2 + 0.2).min(1.0));
        let ahead = (-sole).with_y(0.0).normalize_or(Vec3::Z);
        let (across, near) = (ahead.dot(camera.right), ahead.dot(camera.back));
        // It is painted from its side only, and from before and behind it is by rule.
        let toes = (wear.boots && across.abs() < ASLANT).then(|| {
            let up = (sole.y - ANKLE).clamp(-0.04, 0.1) * SCALE;
            Vec2::new(across, near * 0.5) * TOES_LONG + Vec2::Y * up
        });
        let boot = lay(
            CALF[own].place(&lower, CALF[own].tip),
            (
                tip.rotate(BOOT[own].painted(tread.over)),
                across.abs().max(0.75),
            ),
            wear.boots,
        );
        let [upper, lower, boot] = [upper, lower, boot].map(|part| Lay {
            over: tread.over,
            right_leg: i == 1,
            ..part
        });
        let boot = Lay { toes, ..boot };
        let joints = [camera.see(p[calf]), camera.see(p[foot])];
        legs.push((depth, own, [upper, lower, boot], joints));

        // Whichever foot is down keeps its place on the ground, and the rest is hung from it.
        let firm = (-30.0 * p[ball].y.max(0.0)).exp() + 0.3;
        let ankle = camera.see(p[ball] + sole.with_y(0.0)) - Vec2::Y * 7.0;
        slip += (ankle - boot.root) * firm;
        weight += firm;
    }
    let slip = slip / weight;
    for (depth, own, [mut upper, mut lower, mut boot], [knee, ankle]) in legs {
        // The painted legs are not as long as the bones, so they are drawn out to where the knee is,
        // and from there to the foot. Or else it would slide as the body moves.
        let reach = |piece: &Piece, part: &mut Lay, to: Vec2| {
            let way = to - part.root;
            let long = (Vec2::from(piece.tip) - Vec2::from(piece.root)).length() / STEP;
            part.along = way.normalize_or(part.along);
            part.long = (way.length() / long).clamp(0.02, 1.8);
        };
        reach(&THIGH[own], &mut upper, knee - slip);
        lower.root = THIGH[own].place(&upper, THIGH[own].tip);
        reach(&CALF[own], &mut lower, ankle - slip);
        boot.root = CALF[own].place(&lower, CALF[own].tip);
        pieces.push((depth, THIGH[own], upper));
        pieces.push((depth + 0.01, CALF[own], lower));
        pieces.push((depth + 0.005, BOOT[own], boot));
    }

    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, _, lay) in &mut pieces {
        lay.root += slip;
        // A face is too few pixels to turn a little or to lie across two, so it does neither.
        if lay.head.is_some() && lay.along.dot(Vec2::NEG_Y) > UPRIGHT {
            lay.along = Vec2::NEG_Y;
            let middle = lay.put(HEAD.off([
                f32::from(HEAD.from[0]) + MIDDLE.x,
                f32::from(HEAD.from[1]) + MIDDLE.y,
            ]));
            lay.root += middle.round() - middle;
        }
    }
    pieces
}

/// The art put together as it was painted, with nothing turned: what everyone is to look like.
pub fn goal(trunk: &Trunk) -> Cell {
    let as_is = |piece: &Piece, root: Vec2| Lay::new(root, piece.painted(false), 1.0, false);
    let mut cell = Cell::default();
    let hips = as_is(&trunk.hips, FOOT - Vec2::Y * 64.0);
    let coat = as_is(&trunk.coat, trunk.hips.place(&hips, trunk.hips.tip));
    for side in [1, 0] {
        let thigh = as_is(&THIGH[side], trunk.hips.place(&hips, trunk.thighs[side]));
        let calf = as_is(&CALF[side], THIGH[side].place(&thigh, THIGH[side].tip));
        let boot = as_is(&BOOT[side], CALF[side].place(&calf, CALF[side].tip));
        cell.lay(&THIGH[side], &thigh);
        cell.lay(&BOOT[side], &boot);
        cell.lay(&CALF[side], &calf);
    }
    cell.lay(&trunk.hips, &hips);
    for side in [1, 0] {
        let sleeve = as_is(
            &UPPERARM[side],
            trunk.coat.place(&coat, trunk.shoulders[side]),
        );
        let fore = as_is(
            &FOREARM[side],
            UPPERARM[side].place(&sleeve, UPPERARM[side].tip),
        );
        let hand = as_is(&HAND[side], FOREARM[side].place(&fore, FOREARM[side].tip));
        cell.lay(&FOREARM[side], &fore);
        cell.lay(&HAND[side], &hand);
        cell.lay(&UPPERARM[side], &sleeve);
    }
    cell.lay(&trunk.coat, &coat);
    cell.lay(
        &HEAD,
        &as_is(&HEAD, trunk.coat.place(&coat, trunk.coat.tip)),
    );
    cell
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::Clip;

    #[test]
    fn a_face_is_seen_from_before_and_not_from_behind() {
        let pose = Clip::Idle.at(0.0);
        // Lit skin, lips and eyes. A nape is in the shade of the hair.
        let skin = |yaw: f32| {
            let cell = dress(&Stance::new(Look::Operative, pose, yaw));
            cell.0.iter().filter(|c| matches!(**c, 5 | 8 | 9)).count()
        };
        assert!(skin(TURN) > 60);
        assert!(skin(TURN + PI / 2.0) > 60, "{}", skin(TURN + PI / 2.0));
        assert_eq!(skin(TURN + PI), 0);
    }

    #[test]
    fn limbs_hang_from_their_own_side() {
        for i in 0..72 {
            let yaw = i as f32 * PI / 36.0;
            let camera = Camera::new(yaw);
            // Side on, one shoulder hides the other.
            if camera.right.x.abs() < 0.5 {
                continue;
            }
            let stance = Stance::new(Look::Operative, Clip::Idle.at(0.0), yaw);
            let laid = arrange(&stance);
            let root = |piece: &Piece| {
                laid.iter()
                    .find(|(_, p, _)| p.from == piece.from)
                    .unwrap()
                    .2
                    .root
            };
            for [near, far] in [UPPERARM, THIGH] {
                // The near side is the left, or else the art is turned over.
                let left = (root(&near) - root(&far)).x * if stance.view.over { -1.0 } else { 1.0 };
                assert!(left * camera.right.x > 0.0, "facing {}", camera.facing);
            }
        }
    }

    #[test]
    fn a_man_differs_from_a_woman_above_the_waist_only() {
        let pixels = |build: Build, part: Part| {
            let mut stance = Stance::new(Look::Operative, Clip::Idle.at(0.0), TURN - 0.5);
            stance.build = build;
            let of = |c: u8| c as usize / COLORS == part as usize;
            let cell = dress(&stance);
            cell.0
                .iter()
                .map(|c| if of(*c) { *c } else { 0 })
                .collect::<Vec<_>>()
        };
        let differ = |part| pixels(Build::FEMALE, part) != pixels(Build::MALE, part);
        assert!(differ(Part::Head) && differ(Part::Coat));
        let low = |build| pixels(build, Part::Legs).split_off(WIDTH * 179);
        assert!(low(Build::FEMALE) == low(Build::MALE));
    }

    #[test]
    fn what_is_taken_off_bares_what_is_under_it_and_nothing_else() {
        let worn = |wear: Wear| {
            let mut stance = Stance::new(Look::Operative, Clip::Idle.at(0.0), TURN - 0.5);
            stance.wear = wear;
            let cell = dress(&stance);
            [Part::Coat, Part::Legs, Part::Gear].map(|part| {
                cell.0
                    .iter()
                    .any(|c| *c > 0 && *c as usize / COLORS == part as usize)
            })
        };
        assert_eq!(worn(Wear::ALL), [true, true, true]);
        assert_eq!(worn(Wear::NONE), [false, false, false]);
        let coat = Wear {
            coat: true,
            ..Wear::NONE
        };
        assert_eq!(worn(coat), [true, false, false]);
    }

    /// Everyone who stands still has every piece whole and its own size.
    #[test]
    fn standing_still_is_the_goal() {
        let count = |cell: &Cell, part: Part| {
            cell.0
                .iter()
                .map(|c| c & !RIGHT_LEG)
                .filter(|c| *c > 0 && *c as usize / COLORS == part as usize)
                .count() as f32
        };
        // From the side, one leg hides as much of the other as the stance has it.
        for (trunk, turn, parts) in [
            (&FRONT, -0.5, &[Part::Head, Part::Coat, Part::Legs][..]),
            (&SIDE, -PI / 2.0, &[Part::Head, Part::Coat]),
        ] {
            let goal = goal(trunk);
            let stood = dress(&Stance::new(
                Look::Operative,
                Clip::Idle.at(0.0),
                TURN + turn,
            ));
            for &part in parts {
                let ratio = count(&stood, part) / count(&goal, part);
                assert!((0.85..1.15).contains(&ratio), "{part:?} at {turn}: {ratio}");
            }
        }
    }

    #[test]
    fn a_scheme_changes_colors_and_not_the_drawing() {
        let palette = palette();
        assert_eq!(palette.len(), SCHEMES.len() * PARTS * COLORS * 4);
        assert_eq!(&palette[6 * 4..6 * 4 + 3], &[0xfa, 0x2a, 0x7b]);
    }
}
