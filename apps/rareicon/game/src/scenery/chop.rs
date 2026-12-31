//! Felling a tree. The notch is drawn in steps but the collision footprint
//! never changes, so a half-cut tree keeps blocking the path.

use bevy::prelude::*;

use crate::GameSet;
use crate::actor::attire::{AXE, Slot as GarbSlot, Wearing, Worn};
use crate::actor::memao::Facing;
use crate::actor::player::Player;
use crate::actor::solid::Blocking;
use crate::actor::vitals::Energy;
use crate::scenery::canopy::{Apart, Canopies, CanopyMaterial, Paint, apart_material};
use crate::scenery::drift::Drift;
use crate::scenery::harvest::{Asked, Deed, Requested, What};
use crate::world::calendar::Calendar;
use crate::world::daylight::TimeOfDay;
// `self` and `step_of` are the tests' -- they hold the chop ramp to the blow
// count -- and unused in a build without them.
#[cfg_attr(not(test), allow(unused_imports))]
use crate::scenery::tree::{
    self, Bulk, Cut, Cuts, Felled, Rooted, Side, blocking_for_trunk, blows_to_fell, step_of,
};

#[derive(Event, Message, Debug, Clone, Copy)]
#[allow(
    dead_code,
    reason = "what the message is about; no reader needs either yet"
)]
pub struct Timber {
    pub cell: IVec2,
    pub drawing: u32,
}

/// The seam between who swings (player or minion) and what a blow does, so
/// [`bite`] does not care which is asking.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Bite {
    pub at: Entity,
    /// Decides which way the tree falls.
    pub from: Option<Vec2>,
}

/// A blow is counted when the rig clears its action at the end of the cycle,
/// not by peeking at the rig's uneven timings, which double-counts or misses.
#[derive(Resource, Default)]
struct Swinging {
    at: Option<Entity>,
}

/// Axe reach in world units. At 26 the blade visibly landed on air.
///
/// Public so companions stand at the same distance (`actor::duty::Task::Fell`).
pub const SWING_RANGE: f32 = 20.0;

/// Pixels of forgiveness around the trunk footprint.
const SWING_SLACK: f32 = 5.0;

/// A forward cast rather than a radius, so a trunk behind the player cannot
/// be chopped. The trunk box is the same one that blocks movement.
fn swing_lands(from: Vec2, facing: Vec2, trunk: Vec2, half: Vec2) -> bool {
    let half = half + Vec2::splat(SWING_SLACK);
    let to = trunk - from;

    // Slab test against the trunk box.
    let (mut near, mut far) = (0.0f32, SWING_RANGE);
    for axis in 0..2 {
        let along = facing[axis];
        if along.abs() < f32::EPSILON {
            if to[axis].abs() > half[axis] {
                return false;
            }
            continue;
        }
        let mut entering = (to[axis] - half[axis]) / along;
        let mut leaving = (to[axis] + half[axis]) / along;
        if entering > leaving {
            std::mem::swap(&mut entering, &mut leaving);
        }
        near = near.max(entering);
        far = far.min(leaving);
        if near > far {
            return false;
        }
    }
    true
}

/// Energy per swing. A full pool is about ten swings, so an old tree needs
/// a rest part way. Public because companions pay it too (`duty::Task::effort`).
pub const AXE_COST: u32 = 12 * crate::actor::stats::SCALE;

fn holding_the_axe(worn: &Worn) -> bool {
    worn.get(GarbSlot::Axe).is_some_and(|tool| tool.pick == AXE)
}

pub struct ChopPlugin;

impl Plugin for ChopPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Swinging>()
            .add_message::<Bite>()
            .add_message::<Timber>()
            .add_message::<Toppled>()
            .add_message::<Struck>()
            .add_systems(
                Update,
                // `land` straight after `swing` so a blow lands the same frame.
                (fell_elsewhere, swing, land, shake, fall, knock)
                    .chain()
                    .after(Asked)
                    .in_set(GameSet::Simulate),
            );
    }
}

/// A blow that did not bring the tree down, with the count it came to. Read by
/// `net::ground`, so a second axe carries on from this one.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Struck {
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "nothing sends it alone")
    )]
    pub cell: IVec2,
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "nothing sends it alone")
    )]
    pub blows: u32,
}

/// Keyed by cell because the tree is on its way out of the world by the time
/// `scenery::spoils` reads it.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Toppled {
    /// Read by `net::ground`, which tells the server which tree went.
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "offline nothing asks which")
    )]
    pub cell: IVec2,
    pub bulk: Bulk,
}

/// The player's half of a blow; ends at writing a [`Bite`].
fn swing(
    mut commands: Commands,
    mut asked: MessageReader<Requested>,
    wearing: Wearing,
    mut swinging: ResMut<Swinging>,
    mut bites: MessageWriter<Bite>,
    mut player: Query<(&Transform, Option<&mut Energy>), With<Player>>,
    // Asked of the player's rig only: every party member carries one, and a
    // `single` over all of them failed once the party grew past one.
    swinger: Query<
        (
            Entity,
            &crate::actor::memao::Facing,
            Option<&crate::actor::memao::Working>,
        ),
        With<Player>,
    >,
) {
    // Read before anything that can return, or a swing arrives after the
    // player let go.
    let asked_for = asked
        .read()
        .find_map(|asked| match (asked.deed, asked.found.what) {
            (Deed::Chop, What::Tree(rooted)) if asked.found.lacking.is_none() => {
                Some((asked.found, rooted))
            }
            _ => None,
        });

    let Ok((who, facing, working)) = swinger.single() else {
        return;
    };

    // Counted before this frame's input so letting go of the key never loses
    // a swing already played.
    let landed = match working.is_some() {
        true => None,
        false => swinging.at.take(),
    };

    if let Some(at) = landed {
        bites.write(Bite {
            at,
            from: player
                .single()
                .ok()
                .map(|(player, _)| player.translation.truncate()),
        });
    }

    // `Chop` is a held deed, so a key still down is a message every frame.
    let Some(worn) = wearing.get() else {
        return;
    };
    let (Some((found, rooted)), true) = (asked_for, holding_the_axe(worn)) else {
        return;
    };
    // The cast below is on the flat; reach is what knows a deck from the
    // ground under it.
    if !found.in_reach {
        return;
    }
    let Ok((standing, _)) = player.single() else {
        return;
    };
    let standing = standing.translation.truncate();

    // Cast along the way the player will be turned, or the first press only
    // turns the character and misses.
    let turned = Facing::along(found.foot - standing, Facing::Front);
    if !swing_lands(
        standing,
        turned.heading(),
        found.foot,
        blocking_for_trunk(rooted.drawing).half,
    ) {
        return;
    }

    if working.is_none() {
        // Refused outright rather than half-paid, as in combat: a swing that
        // drains the pool and does not land reads as a broken key.
        if let Ok((_, Some(mut energy))) = player.single_mut() {
            if energy.now() < AXE_COST {
                return;
            }
            energy.take(AXE_COST);
        }

        // The rig only turns a character while moving, so without this the
        // swing goes over the shoulder.
        let toward = crate::actor::memao::Facing::toward(found.foot - standing, *facing);
        commands
            .entity(who)
            .insert(crate::actor::memao::Working::chopping(toward));
        swinging.at = Some(found.entity);
    }
}

fn fell_elsewhere(
    mut commands: Commands,
    felled: Res<Felled>,
    fed: Res<tree::Fed>,
    clock: Res<crate::world::clock::Clock>,
    mut cuts: ResMut<Cuts>,
    standing: Query<(Entity, &Rooted, &GlobalTransform), Without<Falling>>,
    choppers: Query<(&GlobalTransform, &crate::actor::memao::Working), Without<Player>>,
    player: Query<&GlobalTransform, With<Player>>,
) {
    if !felled.is_changed() {
        return;
    }
    let watching = player.single().ok().map(|at| at.translation().truncate());
    for (entity, rooted, at) in &standing {
        // A record is not a felling: the seedling that comes up on one stands
        // on it until it is grown.
        if rooted.planted || tree::grown_at(rooted.cell, clock.0, &felled, &fed).is_some() {
            continue;
        }
        cuts.0.remove(&rooted.cell);
        let foot = at.translation().truncate();
        let chopper = choppers
            .iter()
            .filter(|(_, working)| working.doing() == crate::actor::memao::Doing::Chop)
            .map(|(at, _)| at.translation().truncate())
            .filter(|at| at.distance(foot) < SWING_RANGE * 3.0)
            .min_by(|a, b| a.distance(foot).total_cmp(&b.distance(foot)));
        let away = match chopper.or(watching) {
            Some(from) if foot.x < from.x => -1.0,
            _ => 1.0,
        };
        commands
            .entity(entity)
            .remove::<Blocking>()
            .insert(Falling::tipping(away));
    }
}

/// One system for all swingers so the felled/cut/shaking state a blow needs
/// lives in one place.
fn land(
    mut commands: Commands,
    mut bites: MessageReader<Bite>,
    mut felled: ResMut<Felled>,
    mut cuts: ResMut<Cuts>,
    mut toppled: MessageWriter<Toppled>,
    mut struck: MessageWriter<Struck>,
    clock: Res<crate::world::clock::Clock>,
    shaking: Query<&Shaken>,
    wood: Query<(&Rooted, &GlobalTransform), Without<Falling>>,
) {
    for blow in bites.read() {
        bite(
            blow.at,
            &mut commands,
            &mut felled,
            &mut toppled,
            &mut struck,
            &mut cuts,
            blow.from,
            clock.0.day(),
            &shaking,
            &wood,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn bite(
    at: Entity,
    commands: &mut Commands,
    felled: &mut Felled,
    toppled: &mut MessageWriter<Toppled>,
    struck: &mut MessageWriter<Struck>,
    cuts: &mut Cuts,
    chopper: Option<Vec2>,
    day: u32,
    shaking: &Query<&Shaken>,
    wood: &Query<(&Rooted, &GlobalTransform), Without<Falling>>,
) {
    // The tree may have streamed out with its chunk while the axe was up.
    let Ok((rooted, standing)) = wood.get(at) else {
        return;
    };
    let (rooted, standing) = (*rooted, standing.translation().truncate());

    // The notch opens on the side the chopper stands, fixed on the first blow
    // so walking round a half-cut tree does not move it.
    let side = |standing_at: f32| {
        if chopper.is_some_and(|chopper| chopper.x < standing_at) {
            Side::West
        } else {
            Side::East
        }
    };

    let cut = cuts.0.entry(rooted.cell).or_insert_with(|| Cut {
        blows: 0,
        side: side(standing.x),
        drawing: rooted.drawing,
    });
    cut.blows += 1;
    let cut = *cut;
    // What it was worth when the first blow landed, not what it is worth now:
    // a tree that grew a stage mid-felling would move the finish line.
    let needed = blows_to_fell(cut.drawing);

    if cut.blows >= needed {
        cuts.0.remove(&rooted.cell);
        // Recorded (and spoils raised) now rather than on landing, so a chunk
        // streaming back in mid-fall cannot put up a second copy.
        felled.0.insert(rooted.cell, day);
        toppled.write(Toppled {
            cell: rooted.cell,
            bulk: rooted.bulk(),
        });

        // Away from the chopper rather than toward the notch (always the lit
        // side), which would always fall left and often onto the player.
        let away = chopper.map_or(
            1.0,
            |chopper| {
                if standing.x < chopper.x { -1.0 } else { 1.0 }
            },
        );

        commands
            .entity(at)
            // A lying trunk that kept its footprint would be an invisible wall.
            .remove::<Blocking>()
            .insert(Falling::tipping(away));
        return;
    }

    struck.write(Struck {
        cell: rooted.cell,
        blows: cut.blows,
    });

    // Drawing the notch is `tree::dress_cuts`' job alone.
    commands.entity(at).insert(cut);

    // Inserted fresh so a second blow restarts the shake. `home` is only read
    // from the transform when not already shaking, or the tree walks away.
    let home = shaking.get(at).map_or(standing.x, |ringing| ringing.home);
    commands
        .entity(at)
        .insert(Shaken::struck(home, standing.x, chopper));
}

/// Public because stones use it too (`scenery::mine`): no cracked-boulder art.
///
/// Whole pixels, with the resting place carried so the shake returns exactly;
/// trusting the arithmetic drifts the tree a pixel over twenty swings.
#[derive(Component)]
pub struct Shaken {
    home: f32,
    left: f32,
    /// The crown rings on past the trunk: seconds left of the rustle.
    rustle: f32,
    away: f32,
}

impl Shaken {
    pub fn home(&self) -> f32 {
        self.home
    }

    /// `home` is passed in rather than read off the transform, which is
    /// displaced mid-ring.
    pub fn struck(home: f32, standing: f32, from: Option<Vec2>) -> Shaken {
        Shaken {
            home,
            left: SHAKE_TIME,
            rustle: RUSTLE_TIME,
            away: match from.is_some_and(|from| from.x < standing) {
                true => 1.0,
                false => -1.0,
            },
        }
    }
}

/// Seconds and pixels. Past a couple of pixels it reads as the sprite
/// coming loose.
const SHAKE_TIME: f32 = 0.20;
const SHAKE_THROW: f32 = 2.0;

const SHAKE_BEATS: f32 = 3.5;

/// The leaf keeps going after the trunk has stopped; a crown that settles with
/// the wood reads as one carved lump.
const RUSTLE_TIME: f32 = 0.65;

/// Pixels the outermost leaf is thrown by a blow. Weighted down through the
/// crown by the same sway weight the wind uses, so the boughs barely move.
const RUSTLE_THROW: f32 = 9.0;

const RUSTLE_BEATS: f32 = 4.5;

fn shake(
    mut commands: Commands,
    time: Res<Time>,
    canopies: Res<Canopies>,
    mut materials: ResMut<Assets<CanopyMaterial>>,
    // Stones ring too (`scenery::mine`), and have no crown to rustle.
    mut hit: Query<
        (
            Entity,
            &mut Transform,
            &mut Shaken,
            Option<&Rooted>,
            Option<&Apart>,
        ),
        Without<Falling>,
    >,
) {
    for (entity, mut at, mut ringing, wood, apart) in &mut hit {
        ringing.left -= time.delta_secs();
        ringing.rustle -= time.delta_secs();

        if ringing.left > 0.0 {
            let left = ringing.left / SHAKE_TIME;
            let throw = SHAKE_THROW * left;
            let swing = (left * SHAKE_BEATS * std::f32::consts::TAU).sin();
            // Fractional pixels make every edge shimmer.
            at.translation.x = ringing.home + (ringing.away * throw * swing).round();
        } else {
            at.translation.x = ringing.home;
        }

        if wood.is_none() {
            if ringing.left <= 0.0 {
                commands.entity(entity).remove::<Shaken>();
            }
            continue;
        }

        if ringing.rustle <= 0.0 {
            commands
                .entity(entity)
                .remove::<Shaken>()
                .remove::<Apart>()
                .insert(Paint(canopies.material.clone()));
            continue;
        }

        let left = ringing.rustle / RUSTLE_TIME;
        let own = apart_material(entity, apart, &mut commands, &canopies, &mut materials);
        if let Some(mut own) = materials.get_mut(&own) {
            own.fell = Vec4::new(
                0.0,
                0.0,
                ringing.away * RUSTLE_THROW * left * left,
                (1.0 - left) * RUSTLE_BEATS * std::f32::consts::TAU,
            );
        }
    }
}

/// A component so falling trees can be excluded in queries.
#[derive(Component)]
pub struct Falling {
    /// `-1` west, `1` east.
    away: f32,
    /// Radians off upright, always positive; `away` says which way.
    angle: f32,
    /// Radians per second.
    rate: f32,
    /// Seconds it has been lying still.
    rest: f32,
    landed: bool,
    /// Whether the burst of leaves the landing throws up has been shed.
    shed: bool,
    /// Whether the stump it leaves has been put up.
    stumped: bool,
}

impl Falling {
    fn tipping(away: f32) -> Falling {
        Falling {
            away,
            angle: 0.0,
            rate: 0.0,
            rest: 0.0,
            landed: false,
            shed: false,
            stumped: false,
        }
    }
}

/// Radians; a little past flat so it settles rather than reading as a
/// signpost.
const FALL_OVER: f32 = std::f32::consts::FRAC_PI_2 * 1.06;

/// The lean the axe leaves it with. Without it the tree balances on the sine
/// and never starts.
const FALL_TIP: f32 = 0.08;

/// Radians per second squared with the trunk flat out, which is where the
/// weight has the most leverage. A tree tips slowly and lands hard.
const FALL_PULL: f32 = 12.0;

/// Share of the speed that survives hitting the ground. The butt digs in, so
/// most of it does not.
const FALL_BOUNCE: f32 = 0.18;

/// Radians per second under which a bounce is not worth drawing.
const FALL_LIMP: f32 = 0.35;

/// Seconds lying still before the trunk is taken away and the log put up.
const FALL_SETTLES: f32 = 0.35;

/// Seconds it takes to fade out after that, over the stump it leaves.
const FALL_FADES: f32 = 0.8;

/// Split out of [`fall`] so the arc can be tested without an app. Integrated
/// rather than eased: the pull grows as the trunk comes down off the vertical,
/// which is the difference between a tree going over and a door swinging shut.
fn tip(going: &mut Falling, step: f32) {
    going.rate += FALL_PULL * (going.angle + FALL_TIP).sin() * step;
    going.angle += going.rate * step;

    if going.angle >= FALL_OVER {
        going.angle = FALL_OVER;
        going.landed = true;
        going.rate = if going.rate.abs() < FALL_LIMP {
            0.0
        } else {
            // The butt digs in rather than skidding, so what is left of the
            // speed goes back up the trunk.
            -going.rate * FALL_BOUNCE
        };
    }

    if going.landed && going.rate == 0.0 {
        going.rest += step;
    }
}

fn fall(
    mut commands: Commands,
    time: Res<Time>,
    canopies: Res<Canopies>,
    mut materials: ResMut<Assets<CanopyMaterial>>,
    mut timber: MessageWriter<Timber>,
    mut falling: Query<(
        Entity,
        &Rooted,
        &mut Transform,
        &mut Falling,
        Option<&Apart>,
        Option<&ChildOf>,
    )>,
) {
    for (entity, rooted, mut at, mut going, apart, chunk) in &mut falling {
        let step = time.delta_secs();
        tip(&mut going, step);

        at.rotation = Quat::from_rotation_z(going.away * -going.angle);

        // The crown answers the fall late, and the shade is thrown off the
        // height the trunk has left; both are read off this.
        let own = apart_material(entity, apart, &mut commands, &canopies, &mut materials);
        let faded = ((going.rest - FALL_SETTLES) / FALL_FADES).clamp(0.0, 1.0);
        if let Some(mut own) = materials.get_mut(&own) {
            own.fell = Vec4::new(
                going.away * -going.angle,
                going.away * -going.rate,
                0.0,
                0.0,
            );
            own.grid.z = faded;
        }

        if going.rest < FALL_SETTLES {
            continue;
        }

        // The stump goes up under it as it starts to fade, so there is never a
        // frame with nothing where the tree stood. With the chunk, so it goes
        // when the chunk does and is not put up twice when it streams back.
        if !going.stumped {
            going.stumped = true;
            let mut stump =
                commands.spawn(crate::scenery::tree::stump_at(rooted.cell, rooted.drawing));
            if let Some(chunk) = chunk {
                stump.insert(ChildOf(chunk.parent()));
            }
        }
        if faded < 1.0 {
            continue;
        }

        // Timber on landing: a log exists once the tree is on the ground.
        timber.write(Timber {
            cell: rooted.cell,
            drawing: rooted.drawing,
        });
        commands.entity(entity).despawn();
    }
}

/// Leaves per blow, and the burst a landing throws up.
const KNOCKED_LOOSE: usize = 3;
const KNOCKED_DOWN: usize = 22;

/// Reads the blows rather than being called from them: what the crown sheds is
/// the drift's business, and it already knows the year.
fn knock(
    time: Res<Time>,
    clock: Res<TimeOfDay>,
    calendar: Res<Calendar>,
    mut drift: ResMut<Drift>,
    mut bites: MessageReader<Bite>,
    trees: Query<(&Rooted, &GlobalTransform)>,
    mut landing: Query<(&Rooted, &GlobalTransform, &mut Falling)>,
) {
    let season = crate::scenery::canopy::year(calendar.through(clock.clock));
    let tick = (time.elapsed_secs() * 1000.0) as i32;

    for blow in bites.read() {
        if let Ok((rooted, at)) = trees.get(blow.at) {
            drift.knocked(
                rooted,
                at.translation().truncate(),
                1.0,
                season,
                KNOCKED_LOOSE,
                tick,
            );
        }
    }

    // Thrown up where the crown hits, which is a trunk's length out from the
    // foot, and off a crown that is now lying on the ground.
    for (rooted, at, mut going) in &mut landing {
        if !going.landed || going.shed {
            continue;
        }
        going.shed = true;
        let foot = at.translation().truncate();
        drift.knocked(
            rooted,
            foot + Vec2::new(going.away * rooted.top * CROWN_LIES, 0.0),
            LANDED_HIGH,
            season,
            KNOCKED_DOWN,
            tick.wrapping_add(7),
        );
    }
}

/// Where the crown ends up, as a share of the tree's height out from the foot.
const CROWN_LIES: f32 = 0.78;

/// How much of the crown's height is left to shed from once it is down.
const LANDED_HIGH: f32 = 0.3;

#[cfg(test)]
mod tests {
    use super::*;

    /// A step small enough that the arc is the arithmetic's and not the frame
    /// rate's.
    const STEP: f32 = 1.0 / 240.0;

    fn felled() -> Falling {
        Falling::tipping(1.0)
    }

    fn angle_after(seconds: f32) -> f32 {
        let mut going = felled();
        for _ in 0..(seconds / STEP) as usize {
            tip(&mut going, STEP);
        }
        going.angle
    }

    #[test]
    fn a_tree_tips_before_it_falls() {
        let whole = FALL_OVER;
        let mut going = felled();
        let mut gone = 0.0;
        while !going.landed {
            tip(&mut going, STEP);
            gone += STEP;
            assert!(gone < 5.0, "the tree never went over");
        }

        // The first half of the arc takes longer than the second: a constant
        // rate reads as a door swinging shut.
        let half = (0..)
            .map(|frame| frame as f32 * STEP)
            .find(|at| angle_after(*at) >= whole / 2.0)
            .expect("the tree never reached halfway");
        assert!(
            half > gone * 0.6,
            "the tree was half over in {half}s of a {gone}s fall",
        );
        assert!(gone > 0.7, "a full-grown tree went over in {gone}s");
        assert!(gone < 1.6, "a felled tree took {gone}s to reach the ground");
    }

    #[test]
    fn a_landed_tree_bounces_once_and_lies_still() {
        let mut going = felled();
        let mut bounces = 0;
        let mut was = 0.0;
        for _ in 0..(4.0 / STEP) as usize {
            tip(&mut going, STEP);
            if going.rate < 0.0 && was >= 0.0 {
                bounces += 1;
            }
            was = going.rate;
        }
        assert!(
            (1..=3).contains(&bounces),
            "the trunk bounced {bounces} times",
        );
        assert_eq!(going.angle, FALL_OVER, "the trunk did not settle flat");
        assert!(
            going.rest > FALL_SETTLES,
            "the trunk never lay still long enough to be taken away",
        );
    }

    #[test]
    fn the_crown_rings_on_after_the_trunk_has_stopped() {
        assert!(
            RUSTLE_TIME > SHAKE_TIME * 2.0,
            "the leaf settles with the wood",
        );
    }

    const TRUNK: Vec2 = Vec2::new(20.0, 0.0);
    const HALF: Vec2 = Vec2::new(9.0, 4.0);

    #[test]
    fn felling_is_work_a_player_has_to_pay_for() {
        assert!(AXE_COST > 0, "a wood can be felled for nothing");
        assert!(
            AXE_COST
                < crate::actor::player::PLAYER_STATS.max_ep as u32 * crate::actor::stats::SCALE / 8,
            "a full pool is fewer than eight swings"
        );
    }

    #[test]
    fn the_axe_only_lands_on_wood_it_is_pointed_at() {
        let me = Vec2::ZERO;

        assert!(
            swing_lands(me, Vec2::X, TRUNK, HALF),
            "facing the trunk and beside it, the axe missed"
        );

        // A radius would say yes to all three.
        for away in [Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            assert!(
                !swing_lands(me, away, TRUNK, HALF),
                "the axe hit a tree the player has their back to, facing {away}"
            );
        }

        assert!(
            !swing_lands(Vec2::new(-SWING_RANGE * 2.0, 0.0), Vec2::X, TRUNK, HALF),
            "the axe reached a trunk across the clearing"
        );

        assert!(
            !swing_lands(Vec2::new(0.0, 40.0), Vec2::X, TRUNK, HALF),
            "the axe hit a trunk it was casting past"
        );

        // Inside the footprint: the cast starts in it.
        assert!(
            swing_lands(TRUNK, Vec2::Y, TRUNK, HALF),
            "the axe missed a trunk the player is standing in"
        );
    }

    #[test]
    fn the_slack_is_forgiveness_and_not_a_second_reach() {
        let beside = Vec2::new(0.0, HALF.y + SWING_SLACK * 0.5);
        assert!(
            swing_lands(beside, Vec2::X, TRUNK, HALF),
            "a swing a couple of pixels off the centre line missed"
        );

        let wide = Vec2::new(0.0, HALF.y + SWING_SLACK * 3.0);
        assert!(
            !swing_lands(wide, Vec2::X, TRUNK, HALF),
            "the slack grew the trunk rather than forgiving the aim"
        );
    }

    #[test]
    fn an_old_tree_takes_more_cutting_than_a_sapling() {
        let at = |stage| blows_to_fell(tree::drawing_of(0, stage));
        let seedling = at(tree::Stage::Seedling);
        let sapling = at(tree::Stage::Sapling);
        let oldest = at(tree::Stage::Mature);
        assert!(
            oldest > sapling * 2,
            "a veteran takes {oldest} blows and a sapling {sapling}"
        );
        // A sprout comes up in one pull; a sapling is already work.
        assert_eq!(seedling, 1, "a seedling took {seedling} blows");
        assert!(sapling >= 3, "a sapling takes {sapling} blows");
        assert!(oldest <= 14, "a veteran takes {oldest} blows");

        // Every stage costs more than the one before it, or two of them are the
        // same tree to fell and growing between them shows nowhere.
        let mut before = 0;
        for stage in rareicon_world::props::GROWING {
            let needed = at(stage);
            assert!(needed > before, "{stage:?} takes {needed} blows, no more");
            before = needed;
        }
    }

    #[test]
    fn every_swing_opens_the_wood_further() {
        // A swing that changes nothing reads as a miss.
        for drawing in 0..tree::DRAWINGS {
            let needed = blows_to_fell(drawing);
            // A seedling comes up on the blow that takes it, so there is no
            // part-cut of one to draw.
            if needed < 2 {
                continue;
            }
            // The felling blow is not drawn; the tree is already going.
            let seen: Vec<u32> = (0..needed).map(|blows| step_of(blows, drawing)).collect();

            assert_eq!(seen[0], 0, "drawing {drawing} starts out cut");
            assert!(
                seen[1] > 0,
                "drawing {drawing} shows nothing for its first blow"
            );

            for blow in 1..seen.len() {
                assert!(
                    seen[blow] > seen[blow - 1],
                    "drawing {drawing} shows nothing for blow {blow}: {seen:?}"
                );
            }

            assert_eq!(
                step_of(needed, drawing),
                tree::CHOP_STEPS - 1,
                "drawing {drawing} is felled without being cut through"
            );
        }
    }

    #[test]
    fn a_tree_felled_elsewhere_falls_here() {
        let mut app = App::new();
        app.init_resource::<Felled>()
            .init_resource::<Cuts>()
            .init_resource::<tree::Fed>()
            .init_resource::<crate::world::clock::Clock>()
            .add_systems(Update, fell_elsewhere);
        let cell = IVec2::new(3, -2);
        let tree = app
            .world_mut()
            .spawn((
                Rooted {
                    cell,
                    drawing: 0,
                    planted: false,
                    top: 0.0,
                    wide: 0.0,
                },
                GlobalTransform::default(),
            ))
            .id();
        app.update();
        assert!(app.world().get::<Falling>(tree).is_none());

        app.world_mut().resource_mut::<Felled>().0.insert(cell, 0);
        app.update();
        assert!(app.world().get::<Falling>(tree).is_some());
    }

    #[test]
    fn a_tree_felled_elsewhere_falls_away_from_whoever_felled_it() {
        for (side, away) in [(-1.0, 1.0), (1.0, -1.0)] {
            let mut app = App::new();
            app.init_resource::<Felled>()
                .init_resource::<Cuts>()
                .init_resource::<tree::Fed>()
                .init_resource::<crate::world::clock::Clock>()
                .add_systems(Update, fell_elsewhere);
            let cell = IVec2::new(3, -2);
            let tree = app
                .world_mut()
                .spawn((
                    Rooted {
                        cell,
                        drawing: 0,
                        planted: false,
                        top: 0.0,
                        wide: 0.0,
                    },
                    GlobalTransform::default(),
                ))
                .id();
            app.world_mut().spawn((
                GlobalTransform::from_translation(Vec3::new(side * 12.0, 0.0, 0.0)),
                crate::actor::memao::Working::chopping(Facing::Front),
            ));
            app.world_mut().resource_mut::<Felled>().0.insert(cell, 0);
            app.update();
            let falling = app.world().get::<Falling>(tree).unwrap();
            assert_eq!(falling.away, away, "a chopper on the {side} side");
        }
    }

    /// The record of a felling outlives the stump. A seedling standing on one
    /// was knocked down by every patch that arrived, and put back by the next
    /// restream: trees popping in and out of a clearing.
    #[test]
    fn a_seedling_on_an_old_felling_is_left_standing() {
        let mut app = App::new();
        let cell = IVec2::new(3, -2);
        app.insert_resource(Felled(bevy::platform::collections::HashMap::from_iter([(
            cell, 0,
        )])))
        .init_resource::<Cuts>()
        .init_resource::<tree::Fed>()
        .insert_resource(crate::world::clock::Clock(
            rareicon_world::WorldTime::from_days(rareicon_world::props::STUMP_DAYS as f64),
        ))
        .add_systems(Update, fell_elsewhere);
        let seedling = app
            .world_mut()
            .spawn((
                Rooted {
                    cell,
                    drawing: 0,
                    planted: false,
                    top: 0.0,
                    wide: 0.0,
                },
                GlobalTransform::default(),
            ))
            .id();

        app.world_mut().resource_mut::<Felled>().set_changed();
        app.update();
        assert!(
            app.world().get::<Falling>(seedling).is_none(),
            "a patch knocked the seedling down"
        );
    }
}
