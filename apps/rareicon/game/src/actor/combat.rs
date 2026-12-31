//! Player swings. The blow lands part way through a [`Swinging`], and the
//! target is found at that moment, so a swing can be dodged or walked into.
//! Nothing need be in focus. Rigs draw it by answering [`Swung`]; the blow
//! lands whether or not they do.

use bevy::prelude::*;

use crate::GameSet;
use crate::actor::memao::Facing;
use crate::actor::party::Ours;
use crate::actor::player::Player;
use crate::actor::stats::Stats;
use crate::actor::vitals::{Dead, Energy, Health, Hurt, Inanimate, Mirrored, Rage};
use crate::input::{Action, Bindings};

pub(crate) fn swing_worth(stats: Option<&Stats>, armed: bool) -> u32 {
    // No sheet still swings for something: a zero would fail silently.
    stats.map_or(1, |stats| stats.swing(armed))
}

/// Seconds. The blow lands a little under half way: connecting at the end of
/// the follow-through feels like a miss.
const SWING_TIME: f32 = 0.45;
use rareicon_world::fight::SWING_LANDS;

/// Refused outright below the cost rather than half-paid, like
/// `vitals::SPRINT_FLOOR`: a blow that spends the last of a pool and does
/// nothing reads as a broken key.
pub const SWING_COST: u32 = 16 * crate::actor::stats::SCALE;

pub use rareicon_world::sheet::RAGE_COST;

/// World units. A shade past `harvest::REACH` so a target swaying a pixel
/// mid-swing is not missed.
const REACH_AT_LANDING: f32 = 40.0;

/// Kept by whichever rig knows about weapons (`attire::take_up_arms`), so
/// combat never learns what rig draws the figure.
#[derive(Component, Debug)]
pub struct Armed;

/// On the attacker rather than in a resource, so non-players can swing too.
#[derive(Component, Debug)]
pub struct Swinging {
    /// A direction, not a target: fixed at the start so turning mid-swing does
    /// not drag the blade round.
    toward: Vec2,
    amount: u32,
    timer: Timer,
    landed: bool,
}

#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Swung {
    pub who: Entity,
    /// Normalised.
    pub toward: Vec2,
}

/// The filter is the rule: not already mid-swing, and not dead.
type Swinger = (
    Entity,
    &'static Facing,
    Option<&'static mut Energy>,
    Option<&'static mut Rage>,
    Option<&'static Armed>,
    Option<&'static Stats>,
    Has<Mirrored>,
    Option<&'static crate::actor::attire::Worn>,
);
type Ready = (With<Player>, Without<Swinging>, Without<Dead>);

/// Alive and not ours, the same test `vitals` uses: `With<Health>` alone once
/// let boulders join the fight. Deliberately not filtered on `Hostile`: a
/// swing at something neutral is how a fight starts.
type Hittable = (
    With<Health>,
    Without<Inanimate>,
    Without<Ours>,
    Without<Dead>,
    Without<crate::actor::vitals::Hidden>,
);

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Swung>()
            // Lands in `Movement`, before `vitals::strike` reads blows in
            // `Simulate`, so a hit resolves on the frame it lands.
            .add_systems(
                Update,
                (swing.in_set(GameSet::Input), land.in_set(GameSet::Movement)),
            );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Blow {
    Slash,
    Fury,
}

/// The spell a wand in the sword's hand looses in place of a swing.
fn wand_in(worn: Option<&crate::actor::attire::Worn>) -> Option<crate::actor::spell::Spell> {
    let held = worn?.get(crate::actor::attire::Slot::Sword)?;
    let casts = rareicon_world::items::Garb::from(held).casts()?;
    crate::actor::spell::WIELDED
        .into_iter()
        .find(|spell| spell.rules() == casts)
}

/// Both keys in one system so the second cannot grow its own rules.
pub(crate) fn swing(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    mut swings: MessageWriter<Swung>,
    mut casts: MessageWriter<crate::actor::spell::Cast>,
    mut player: Query<Swinger, Ready>,
) {
    let asked = match (
        bound.just_pressed(Action::Slash, &keys),
        bound.just_pressed(Action::Rage, &keys),
    ) {
        // Both at once is the cheaper one.
        (true, _) => Blow::Slash,
        (false, true) => Blow::Fury,
        (false, false) => return,
    };
    let Ok((who, facing, energy, rage, armed, stats, mirrored, worn)) = player.single_mut() else {
        return;
    };
    if let Some(spell) = wand_in(worn) {
        match asked {
            Blow::Slash => {
                casts.write(crate::actor::spell::Cast::on(who, spell));
            }
            // Nothing yet: the wand's second blow waits on its animation.
            Blow::Fury => {}
        }
        return;
    }

    let worth = swing_worth(stats, armed.is_some());
    let amount = match asked {
        Blow::Slash => {
            if let Some(mut energy) = energy {
                if energy.now() < SWING_COST {
                    return;
                }
                // Still refused when short, since the server refuses it too;
                // the paying is `mmorpg_net::dim2::swing`'s.
                if !mirrored {
                    energy.take(SWING_COST);
                }
            }
            worth
        }
        Blow::Fury => {
            if let Some(mut rage) = rage {
                if rage.now() < RAGE_COST {
                    return;
                }
                rage.take(RAGE_COST);
            }
            rareicon_world::sheet::fury(worth)
        }
    };

    let toward = facing.heading();
    commands.entity(who).insert(Swinging {
        toward,
        // Fixed at the start so sheathing mid-swing cannot weaken it.
        amount,
        timer: Timer::from_seconds(SWING_TIME, TimerMode::Once),
        landed: false,
    });
    swings.write(Swung { who, toward });
}

fn land(
    time: Res<Time>,
    mut commands: Commands,
    mut blows: MessageWriter<Hurt>,
    mut swinging: Query<(Entity, &Transform, &mut Swinging)>,
    targets: Query<(Entity, &GlobalTransform), Hittable>,
) {
    for (who, at, mut swing) in &mut swinging {
        let over = swing.timer.tick(time.delta()).is_finished();

        if !swing.landed && swing.timer.elapsed_secs() >= SWING_LANDS {
            swing.landed = true;
            if let Some(target) = in_the_way(at.translation.truncate(), swing.toward, &targets) {
                blows.write(Hurt {
                    target,
                    amount: swing.amount,
                    from: Some(who),
                    guarded: true,
                    soaked: true,
                });
            }
        }

        if over {
            commands.entity(who).remove::<Swinging>();
        }
    }
}

/// The nearest only: a sword that hit everything in its arc would be a
/// different weapon.
fn in_the_way(
    from: Vec2,
    toward: Vec2,
    targets: &Query<(Entity, &GlobalTransform), Hittable>,
) -> Option<Entity> {
    targets
        .iter()
        .filter_map(|(who, at)| {
            let there = at.translation().truncate();
            caught(from, toward, there).then(|| (who, from.distance(there)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(who, _)| who)
}

/// Public so `net::strike` picks its target by the same rule the local swing
/// lands by.
pub fn caught(from: Vec2, toward: Vec2, there: Vec2) -> bool {
    // With height, so a blow does not land between a tower's deck and the
    // ground under it; the arc is still judged on the ground.
    let gap = rareicon_world::structures::apart(from, there, crate::iso::now());
    if gap > REACH_AT_LANDING {
        return false;
    }
    rareicon_world::fight::in_arc(there - from, gap, toward)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: u32 = 60 * crate::actor::stats::SCALE;

    #[test]
    fn a_blow_lands_before_the_swing_is_over() {
        assert!(SWING_LANDS > 0.0, "the blow lands before the swing starts");
        assert!(SWING_LANDS < SWING_TIME * 0.5, "the blow lands too late");
    }

    #[test]
    fn a_swing_reaches_at_least_as_far_as_it_could_be_started_from() {
        assert!(REACH_AT_LANDING >= crate::scenery::harvest::REACH);
    }

    #[test]
    fn a_bare_hand_is_worth_less_than_a_weapon_but_is_not_nothing() {
        use crate::actor::player::PLAYER_STATS;

        let armed = swing_worth(Some(&PLAYER_STATS), true);
        let bare = swing_worth(Some(&PLAYER_STATS), false);
        assert!(bare > 0, "an unarmed player cannot fight at all");
        assert!(armed > bare, "drawing a weapon changes nothing");

        let feeble = Stats {
            attack: 1,
            ..Stats::NOTHING
        };
        // A whole point, in the units a blow is counted in (`stats::SCALE`).
        assert_eq!(
            swing_worth(Some(&feeble), false),
            crate::actor::stats::SCALE / 3
        );
    }

    fn arena() -> (App, Entity, Entity) {
        use crate::actor::vitals::Struck;

        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_message::<Swung>()
            .add_message::<Hurt>()
            .add_message::<Struck>()
            .add_message::<crate::actor::spell::Cast>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::input::Bindings>()
            .add_systems(Update, (swing, land).chain());

        let player = app
            .world_mut()
            .spawn((
                Player,
                Facing::Right,
                Transform::from_xyz(0.0, 0.0, 0.0),
                Energy::new(FULL),
                Rage::new(FULL),
            ))
            .id();
        let worm = at_hand(&mut app, Vec2::new(20.0, 0.0));
        (app, player, worm)
    }

    fn at_hand(app: &mut App, at: Vec2) -> Entity {
        use crate::actor::vitals::Health;

        app.world_mut()
            .spawn((
                Health::new(6),
                Transform::from_xyz(at.x, at.y, 0.0),
                GlobalTransform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }

    fn slash(app: &mut App) {
        press(app, KeyCode::KeyQ);
    }

    fn fury(app: &mut App) {
        press(app, KeyCode::KeyE);
    }

    fn tick(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    fn worn(app: &App) -> Entity {
        app.world()
            .iter_entities()
            .find(|body| body.contains::<Player>())
            .expect("a player")
            .id()
    }

    fn blows(app: &App) -> Vec<Hurt> {
        let messages = app.world().resource::<Messages<Hurt>>();
        let mut reader = messages.get_cursor();
        reader.read(messages).copied().collect()
    }

    fn casts(app: &App) -> Vec<crate::actor::spell::Cast> {
        let messages = app
            .world()
            .resource::<Messages<crate::actor::spell::Cast>>();
        let mut reader = messages.get_cursor();
        reader.read(messages).copied().collect()
    }

    fn holding_a_wand(app: &mut App, player: Entity) {
        use crate::actor::attire::{Garb, Slot, Worn};
        use rareicon_world::items::{WAND, WOODEN};

        let mut worn = Worn::default();
        worn.wear(Garb::new(Slot::Sword, WAND, WOODEN));
        app.world_mut().entity_mut(player).insert(worn);
    }

    #[test]
    fn with_a_wand_in_hand_the_slash_key_looses_its_shard_instead() {
        use crate::actor::spell::Spell;

        let (mut app, player, _) = arena();
        holding_a_wand(&mut app, player);
        slash(&mut app);
        let asked = casts(&app);
        assert_eq!(asked.len(), 1, "the key cast {} times", asked.len());
        assert_eq!((asked[0].who, asked[0].spell), (player, Spell::IceShard));
        assert!(
            app.world().get::<Swinging>(player).is_none(),
            "a wand swung like a sword"
        );
    }

    #[test]
    fn with_a_wand_in_hand_the_rage_key_does_nothing_yet() {
        let (mut app, player, _) = arena();
        holding_a_wand(&mut app, player);
        fury(&mut app);
        assert!(casts(&app).is_empty(), "the rage key cast something");
        assert!(app.world().get::<Swinging>(player).is_none());
        assert_eq!(
            app.world().get::<Rage>(player).unwrap().now(),
            FULL,
            "rage was spent on nothing"
        );
    }

    #[test]
    fn without_a_wand_the_slash_key_casts_nothing() {
        let (mut app, player, _) = arena();
        slash(&mut app);
        assert!(casts(&app).is_empty());
        assert!(app.world().get::<Swinging>(player).is_some());
    }

    #[test]
    fn the_key_swings_at_whatever_is_in_front_without_being_told() {
        let (mut app, player, worm) = arena();
        slash(&mut app);

        assert!(
            app.world().get::<Swinging>(player).is_some(),
            "the key did nothing"
        );
        assert!(
            blows(&app).is_empty(),
            "the swing landed the moment it started"
        );

        tick(&mut app, SWING_LANDS + 0.01);
        let landed = blows(&app);
        assert_eq!(landed.len(), 1, "{} blows for one swing", landed.len());
        assert_eq!(landed[0].target, worm);
        assert_eq!(landed[0].from, Some(player));

        tick(&mut app, 0.05);
        tick(&mut app, 0.05);
        assert!(blows(&app).is_empty(), "one swing landed twice");

        tick(&mut app, SWING_TIME);
        assert!(
            app.world().get::<Swinging>(player).is_none(),
            "the swing never ended"
        );
    }

    #[test]
    fn swinging_at_nothing_is_allowed() {
        let (mut app, player, worm) = arena();
        app.world_mut().entity_mut(worm).despawn();
        slash(&mut app);

        assert!(
            app.world().get::<Swinging>(player).is_some(),
            "an empty field refused the swing"
        );
        tick(&mut app, SWING_LANDS + 0.01);
        assert!(blows(&app).is_empty(), "a blow landed on nothing");
    }

    #[test]
    fn a_swing_lands_on_whatever_walked_into_it() {
        let (mut app, _, worm) = arena();
        app.world_mut().entity_mut(worm).despawn();
        slash(&mut app);

        let walked_in = at_hand(&mut app, Vec2::new(18.0, 0.0));
        tick(&mut app, SWING_LANDS + 0.01);
        let landed = blows(&app);
        assert_eq!(landed.len(), 1);
        assert_eq!(landed[0].target, walked_in);
    }

    #[test]
    fn a_target_that_left_during_the_swing_is_missed() {
        let (mut app, _, worm) = arena();
        slash(&mut app);

        app.world_mut().entity_mut(worm).despawn();
        tick(&mut app, SWING_LANDS + 0.01);
        assert!(blows(&app).is_empty(), "a blow landed on nothing");
    }

    #[test]
    fn a_target_that_walked_out_of_range_during_the_swing_is_missed() {
        let (mut app, _, worm) = arena();
        slash(&mut app);

        let far = REACH_AT_LANDING * 3.0;
        *app.world_mut().get_mut::<GlobalTransform>(worm).unwrap() =
            GlobalTransform::from_xyz(far, 0.0, 0.0);
        tick(&mut app, SWING_LANDS + 0.01);
        assert!(blows(&app).is_empty(), "the sword reached {far} units");
    }

    #[test]
    fn a_swing_does_not_land_behind_the_body() {
        let (mut app, _, worm) = arena();
        *app.world_mut().get_mut::<GlobalTransform>(worm).unwrap() =
            GlobalTransform::from_xyz(-20.0, 0.0, 0.0);
        slash(&mut app);
        tick(&mut app, SWING_LANDS + 0.01);
        assert!(blows(&app).is_empty(), "the swing came out of its own back");
    }

    #[test]
    fn something_standing_on_you_is_hit_whichever_way_you_face() {
        let (mut app, _, worm) = arena();
        *app.world_mut().get_mut::<GlobalTransform>(worm).unwrap() =
            GlobalTransform::from_xyz(-2.0, 1.0, 0.0);
        slash(&mut app);
        tick(&mut app, SWING_LANDS + 0.01);
        assert_eq!(blows(&app).len(), 1, "a creature underfoot went unhit");
    }

    #[test]
    fn the_nearest_of_two_is_the_one_that_is_hit() {
        let (mut app, _, near) = arena();
        let far = at_hand(&mut app, Vec2::new(35.0, 0.0));
        slash(&mut app);
        tick(&mut app, SWING_LANDS + 0.01);
        let landed = blows(&app);
        assert_eq!(landed.len(), 1, "one swing hit a crowd");
        assert_eq!(landed[0].target, near, "it reached past the near one");
        assert_ne!(landed[0].target, far);
    }

    #[test]
    fn nothing_of_ours_is_ever_swung_at() {
        // A companion and a minion both ended up hittable once already.
        let (mut app, _, worm) = arena();
        app.world_mut().entity_mut(worm).insert(Ours);
        slash(&mut app);
        tick(&mut app, SWING_LANDS + 0.01);
        assert!(blows(&app).is_empty(), "the player hit their own party");
    }

    #[test]
    fn a_stone_is_not_something_to_swing_at() {
        let (mut app, _, worm) = arena();
        app.world_mut().entity_mut(worm).insert(Inanimate);
        slash(&mut app);
        tick(&mut app, SWING_LANDS + 0.01);
        assert!(blows(&app).is_empty(), "the sword went at the scenery");
    }

    #[test]
    fn one_key_press_is_one_swing() {
        let (mut app, player, _) = arena();
        slash(&mut app);
        let spent = app.world().get::<Energy>(player).unwrap().now();

        tick(&mut app, SWING_TIME * 0.5);
        slash(&mut app);
        assert_eq!(
            app.world().get::<Energy>(player).unwrap().now(),
            spent,
            "a second swing started inside the first"
        );
    }

    #[test]
    fn swinging_costs_energy_and_an_empty_player_cannot_swing() {
        let (mut app, player, _) = arena();
        slash(&mut app);
        assert_eq!(
            app.world().get::<Energy>(player).unwrap().now(),
            FULL - SWING_COST
        );

        tick(&mut app, SWING_TIME + 0.01);
        app.world_mut()
            .get_mut::<Energy>(player)
            .unwrap()
            .take(FULL);
        slash(&mut app);
        assert!(app.world().get::<Swinging>(player).is_none());
        assert_eq!(app.world().get::<Energy>(player).unwrap().now(), 0);
    }

    #[test]
    fn a_swing_the_server_bills_is_thrown_but_not_paid_for_here() {
        let (mut app, player, _) = arena();
        app.world_mut().entity_mut(player).insert(Mirrored);
        slash(&mut app);
        assert!(app.world().get::<Swinging>(player).is_some());
        assert_eq!(app.world().get::<Energy>(player).unwrap().now(), FULL);

        tick(&mut app, SWING_TIME + 0.01);
        app.world_mut()
            .get_mut::<Energy>(player)
            .unwrap()
            .take(FULL - (SWING_COST - 1));
        slash(&mut app);
        assert!(
            app.world().get::<Swinging>(player).is_none(),
            "swung on a pool the server would refuse"
        );
    }

    #[test]
    fn the_rage_swing_is_paid_for_out_of_the_other_pool() {
        let (mut app, player, _) = arena();
        fury(&mut app);

        assert_eq!(
            app.world().get::<Rage>(player).unwrap().now(),
            FULL - RAGE_COST,
            "the rage swing was free"
        );
        assert_eq!(
            app.world().get::<Energy>(player).unwrap().now(),
            FULL,
            "the rage swing was billed to energy as well"
        );
    }

    #[test]
    fn rage_is_worth_more_than_energy_and_runs_out_sooner() {
        // Two worlds: ending one swing to start the next would end the one
        // being measured.
        let (mut angry, _, _) = arena();
        fury(&mut angry);
        let hard = angry.world().get::<Swinging>(worn(&angry)).unwrap().amount;

        let (mut plain, player, _) = arena();
        slash(&mut plain);
        let ordinary = plain.world().get::<Swinging>(player).unwrap().amount;

        assert!(
            hard > ordinary,
            "the rage swing ({hard}) is worth no more than the plain one ({ordinary})"
        );
    }

    #[test]
    fn an_empty_rage_bar_swings_at_nothing_rather_than_for_free() {
        let (mut app, player, _) = arena();
        app.world_mut().get_mut::<Rage>(player).unwrap().take(FULL);
        fury(&mut app);

        assert!(
            app.world().get::<Swinging>(player).is_none(),
            "an empty bar still swung"
        );
        assert_eq!(
            app.world().get::<Rage>(player).unwrap().now(),
            0,
            "a refused swing was billed anyway"
        );
    }

    #[test]
    fn a_swing_says_which_way_the_body_turned() {
        let (mut app, player, _) = arena();
        slash(&mut app);

        let messages = app.world().resource::<Messages<Swung>>();
        let mut reader = messages.get_cursor();
        let raised: Vec<Swung> = reader.read(messages).copied().collect();
        assert_eq!(raised.len(), 1);
        assert_eq!(raised[0].who, player);
        let on_screen = crate::actor::camera::on_screen(raised[0].toward).normalize();
        assert!(
            on_screen.x > 0.9,
            "swung {:?}, {on_screen:?} on the screen, while facing right on it",
            raised[0].toward
        );
    }

    /// The figure is turned by the way it goes on the screen, so its swing goes
    /// that way too: read as a way on the map, a figure facing down the screen
    /// missed a slime down and to the right of it.
    #[test]
    fn a_swing_goes_the_way_the_figure_faces_on_the_screen() {
        let (mut app, player, worm) = arena();
        app.world_mut().despawn(worm);
        *app.world_mut().get_mut::<Facing>(player).unwrap() = Facing::Front;
        let slime = at_hand(
            &mut app,
            crate::actor::camera::from_screen(Vec2::new(0.6, -0.8)) * 25.0,
        );
        slash(&mut app);
        tick(&mut app, SWING_LANDS + 0.01);

        let landed = blows(&app);
        assert_eq!(landed.len(), 1, "the swing missed what it faced");
        assert_eq!(landed[0].target, slime);
    }
}
