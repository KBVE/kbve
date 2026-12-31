//! Ships that come and go at the station while the player is near: each
//! flies in from far off, slows over a free pad, settles on its deck, stays
//! a while, lifts and leaves. Some are already docked when the player
//! arrives. A pad a ship of the player's is on or over is never taken.

use bevy::prelude::*;

use super::{Pad, Pads};
use crate::actors::camera::Eye;
use crate::craft::jets::Thrust;
use crate::craft::ship::Ship;

/// The eye this near the station, ships come and go; further, there are none.
const NEAR: f32 = 12_000.0;
/// Pads taken by visitors at most, and how many are docked as the player
/// first comes near.
const BERTHS: usize = 12;
const DOCKED_AT_FIRST: usize = 7;
/// Seconds between one arriving and the next.
const EVERY: f32 = 8.0;
/// Out from its pad, and up, where a ship comes from and goes to.
const OFF: f32 = 5_500.0;
const OFF_UP: f32 = 700.0;
/// Over the deck a ship stops before settling, and metres a second it flies.
const HOVER: f32 = 30.0;
const CRUISE: f32 = 260.0;
/// Seconds to settle onto the deck, and to lift off it.
const SETTLE: f32 = 6.0;
const LIFT: f32 = 4.0;
/// Seconds a ship stays docked, least and most.
const STAY: (f32, f32) = (45.0, 150.0);
/// A ship of the player's this near a pad's deck, or its hover, keeps it.
const KEPT: f32 = 30.0;
/// Sizes a visitor comes in: the fighter's hull as smaller and larger craft.
const SIZES: [f32; 3] = [0.85, 1.0, 1.25];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Leg {
    Inbound,
    Settling,
    Docked,
    Lifting,
    Outbound,
}

/// A visiting ship: its pad, how far through its leg it is, and how long
/// that leg and its stay last.
#[derive(Component, Debug)]
pub struct Visitor {
    pad: usize,
    leg: Leg,
    t: f32,
    took: f32,
    stay: f32,
}

#[derive(Resource)]
struct Arrivals {
    wait: f32,
    seed: u64,
    near: bool,
}

impl Default for Arrivals {
    fn default() -> Self {
        Self {
            wait: 0.0,
            seed: 0x9e37_79b9_7f4a_7c15,
            near: false,
        }
    }
}

impl Arrivals {
    fn roll(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }
}

pub struct VisitorsPlugin;

impl Plugin for VisitorsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Arrivals>()
            .add_systems(Update, (arrive, fly).chain());
    }
}

/// Where a ship is and which way it faces, `t` through `leg` at `pad`.
fn pose(pad: &Pad, leg: Leg, t: f32) -> (Vec3, Vec3) {
    let hover = pad.deck + Vec3::Y * HOVER;
    let off = pad.deck + pad.out * OFF + Vec3::Y * OFF_UP;
    let inward = -pad.out;
    match leg {
        Leg::Inbound => {
            let eased = 1.0 - (1.0 - t).powi(2);
            let bend = pad.deck + pad.out * OFF * 0.3 + Vec3::Y * HOVER * 3.0;
            (bezier(off, bend, hover, eased), inward)
        }
        Leg::Settling => (hover.lerp(pad.deck, smooth(t)), inward),
        Leg::Docked => (pad.deck, inward),
        Leg::Lifting => (pad.deck.lerp(hover, smooth(t)), inward),
        Leg::Outbound => {
            let eased = t * t;
            let bend = pad.deck + pad.out * OFF * 0.3 + Vec3::Y * HOVER * 3.0;
            let turned = inward.lerp(pad.out, smooth((t * 4.0).min(1.0)));
            (bezier(hover, bend, off, eased), turned)
        }
    }
}

fn bezier(a: Vec3, b: Vec3, c: Vec3, t: f32) -> Vec3 {
    a.lerp(b, t).lerp(b.lerp(c, t), t)
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Seconds a leg takes.
fn took(pad: &Pad, leg: Leg) -> f32 {
    match leg {
        Leg::Inbound | Leg::Outbound => {
            let (from, _) = pose(pad, leg, 0.0);
            let (to, _) = pose(pad, leg, 1.0);
            from.distance(to) * 1.3 / CRUISE
        }
        Leg::Settling => SETTLE,
        Leg::Lifting => LIFT,
        Leg::Docked => 0.0,
    }
}

/// The pads no visitor holds and no ship of the player's is on or over.
fn free(pads: &[Pad], visitors: &[usize], ours: &[Vec3]) -> Vec<usize> {
    (0..pads.len())
        .filter(|i| !visitors.contains(i))
        .filter(|&i| {
            let pad = &pads[i];
            ours.iter().all(|ship| {
                ship.distance(pad.deck) > KEPT && ship.distance(pad.deck + Vec3::Y * HOVER) > KEPT
            })
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn arrive(
    mut commands: Commands,
    time: Res<Time>,
    pads: Res<Pads>,
    assets: Res<AssetServer>,
    mut arrivals: ResMut<Arrivals>,
    eye: Query<&GlobalTransform, With<Eye>>,
    ours: Query<&GlobalTransform, With<Ship>>,
    station: Query<(Entity, &GlobalTransform, &Visibility), With<super::Station>>,
    visitors: Query<(Entity, &Visitor)>,
) {
    let (Ok(eye), Ok((root, stood, seen))) = (eye.single(), station.single()) else {
        return;
    };
    let near = *seen != Visibility::Hidden
        && !pads.0.is_empty()
        && eye.translation().distance(stood.translation()) < NEAR;
    if !near {
        if arrivals.near {
            for (entity, _) in &visitors {
                commands.entity(entity).despawn();
            }
            arrivals.near = false;
        }
        return;
    }
    // In the station's frame, as its pads are.
    let local = stood.affine().inverse();
    let ours: Vec<Vec3> = ours
        .iter()
        .map(|ship| local.transform_point3(ship.translation()))
        .collect();
    let mut held: Vec<usize> = visitors.iter().map(|(_, v)| v.pad).collect();
    let berth = |arrivals: &mut Arrivals, held: &mut Vec<usize>| {
        let open = free(&pads.0, held, &ours);
        if open.is_empty() || held.len() >= BERTHS {
            return None;
        }
        let pad = open[(arrivals.roll() * open.len() as f32) as usize % open.len()];
        held.push(pad);
        Some(pad)
    };
    if !arrivals.near {
        arrivals.near = true;
        arrivals.wait = EVERY;
        for _ in 0..DOCKED_AT_FIRST {
            let Some(pad) = berth(&mut arrivals, &mut held) else {
                break;
            };
            let stay = STAY.0 + (STAY.1 - STAY.0) * arrivals.roll();
            let size = SIZES[(arrivals.roll() * SIZES.len() as f32) as usize % SIZES.len()];
            let visitor = Visitor {
                pad,
                leg: Leg::Docked,
                t: arrivals.roll(),
                took: 0.0,
                stay,
            };
            spawn(&mut commands, &assets, root, &pads.0[pad], visitor, size);
        }
        return;
    }
    arrivals.wait -= time.delta_secs();
    if arrivals.wait > 0.0 {
        return;
    }
    arrivals.wait = EVERY * (0.6 + 0.8 * arrivals.roll());
    let Some(pad) = berth(&mut arrivals, &mut held) else {
        return;
    };
    let stay = STAY.0 + (STAY.1 - STAY.0) * arrivals.roll();
    let size = SIZES[(arrivals.roll() * SIZES.len() as f32) as usize % SIZES.len()];
    let visitor = Visitor {
        pad,
        leg: Leg::Inbound,
        t: 0.0,
        took: took(&pads.0[pad], Leg::Inbound),
        stay,
    };
    spawn(&mut commands, &assets, root, &pads.0[pad], visitor, size);
}

/// A visitor, in the station's frame: carried with it wherever it is drawn.
fn spawn(
    commands: &mut Commands,
    assets: &AssetServer,
    root: Entity,
    pad: &Pad,
    visitor: Visitor,
    size: f32,
) {
    let (at, facing) = pose(pad, visitor.leg, visitor.t);
    let mut ship = commands.spawn((
        Name::new("visitor"),
        Transform::from_translation(at)
            .looking_to(facing.with_y(0.0).normalize_or(Vec3::NEG_Z), Vec3::Y)
            .with_scale(Vec3::splat(size)),
        Visibility::default(),
        crate::craft::jets::JetsOf("fighter"),
        visitor,
        ChildOf(root),
    ));
    if crate::craft::ship::model_fetched() {
        ship.with_child(WorldAssetRoot(
            assets.load(GltfAssetLabel::Scene(0).from_asset(crate::craft::ship::MODEL)),
        ));
    }
}

/// What a visitor's engines burn `t` through `leg`, in its own frame (z
/// astern): the mains driving it in and braking at the end, the belly
/// holding it over the pad, lifting it, then the mains at full out.
fn thrust(leg: Leg, t: f32) -> Thrust {
    let running = Thrust {
        running: true,
        idle: crate::craft::jets::IDLE,
        hover: crate::craft::jets::HOVER,
        boost: 1.0,
        ..default()
    };
    match leg {
        Leg::Inbound => Thrust {
            push: Vec3::Z * if t < 0.7 { -(1.0 - t / 0.7) } else { 0.6 },
            hover: crate::craft::jets::HOVER * t,
            ..running
        },
        Leg::Settling => running,
        Leg::Docked => Thrust::default(),
        Leg::Lifting => Thrust {
            push: Vec3::Y,
            ..running
        },
        Leg::Outbound => Thrust {
            push: Vec3::NEG_Z,
            boost: 1.0 + 0.6 * t,
            hover: 0.0,
            ..running
        },
    }
}

fn fly(
    mut commands: Commands,
    time: Res<Time>,
    pads: Res<Pads>,
    mut visitors: Query<(Entity, &mut Visitor, &mut Transform, Option<&mut Thrust>)>,
) {
    let dt = time.delta_secs();
    for (entity, mut visitor, mut at, burning) in &mut visitors {
        let Some(pad) = pads.0.get(visitor.pad) else {
            commands.entity(entity).despawn();
            continue;
        };
        if visitor.leg == Leg::Docked {
            visitor.t += dt / visitor.stay;
        } else {
            visitor.t += dt / visitor.took.max(0.01);
        }
        if visitor.t >= 1.0 {
            let next = match visitor.leg {
                Leg::Inbound => Leg::Settling,
                Leg::Settling => Leg::Docked,
                Leg::Docked => Leg::Lifting,
                Leg::Lifting => Leg::Outbound,
                Leg::Outbound => {
                    commands.entity(entity).despawn();
                    continue;
                }
            };
            visitor.leg = next;
            visitor.t = 0.0;
            visitor.took = took(pad, next);
        }
        if let Some(mut burning) = burning {
            burning.set_if_neq(thrust(visitor.leg, visitor.t));
        }
        let (place, facing) = pose(pad, visitor.leg, visitor.t);
        at.translation = place;
        if let Some(facing) = facing.with_y(0.0).try_normalize() {
            at.look_to(facing, Vec3::Y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad() -> Pad {
        Pad {
            deck: Vec3::new(100.0, 15_000.0, 0.0),
            out: Vec3::X,
            half: Vec2::splat(super::super::PAD_HALF),
        }
    }

    #[test]
    fn a_visit_runs_from_far_off_down_onto_the_deck_and_back_out() {
        let pad = pad();
        let (start, _) = pose(&pad, Leg::Inbound, 0.0);
        assert!(start.distance(pad.deck) > OFF * 0.9);
        let (over, _) = pose(&pad, Leg::Inbound, 1.0);
        assert!(over.distance(pad.deck + Vec3::Y * HOVER) < 1e-2);
        let (down, facing) = pose(&pad, Leg::Settling, 1.0);
        assert!(down.distance(pad.deck) < 1e-2, "it sits on the deck");
        assert!(facing.dot(-pad.out) > 0.99, "nose to the station");
        let (up, _) = pose(&pad, Leg::Lifting, 1.0);
        assert!(up.distance(over) < 1e-2, "it lifts from where it settled");
        let (gone, facing) = pose(&pad, Leg::Outbound, 1.0);
        assert!(gone.distance(start) < 1e-2, "it leaves the way it came");
        assert!(facing.dot(pad.out) > 0.99, "turned to go");
    }

    #[test]
    fn each_leg_joins_the_next_without_a_jump() {
        let pad = pad();
        let legs = [
            Leg::Inbound,
            Leg::Settling,
            Leg::Docked,
            Leg::Lifting,
            Leg::Outbound,
        ];
        for pair in legs.windows(2) {
            let (end, _) = pose(&pad, pair[0], 1.0);
            let (start, _) = pose(&pad, pair[1], 0.0);
            assert!(end.distance(start) < 1e-2, "{:?} to {:?}", pair[0], pair[1]);
        }
    }

    #[test]
    fn a_pad_held_or_under_a_ship_of_ours_is_not_free() {
        let pads = vec![
            pad(),
            Pad {
                deck: Vec3::new(200.0, 15_000.0, 0.0),
                out: Vec3::X,
                half: Vec2::splat(super::super::PAD_HALF),
            },
            Pad {
                deck: Vec3::new(300.0, 15_000.0, 0.0),
                out: Vec3::X,
                half: Vec2::splat(super::super::PAD_HALF),
            },
        ];
        let ours = [pads[2].deck + Vec3::Y * (HOVER + 5.0)];
        assert_eq!(free(&pads, &[0], &ours), vec![1]);
    }
}
