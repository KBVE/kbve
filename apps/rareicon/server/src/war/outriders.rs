//! A side's outriders: the squads docs/battledb's outrider row sends ahead to
//! look. They see further and walk faster than a soldier, carry less health,
//! and tell their commander what they see. See `docs/plans/rareicon-war-sim`
//! and #8.

use bevy::ecs::entity::EntityHashMap;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Downed, Position, Soldier, WarSighting};
use mmorpg_net::{GameChannel, Health};
use rareicon_world::array::{self, Odds};

use super::{Banner, Commanded, Commander, General, Leg, Regiment, SIDES, Word, next_leg};
use crate::combat::Landed;
use crate::conduct::{Can, Conduct, Goal};
use crate::route::Headway;
use crate::session::Fallen;
use crate::sight::SeenBy;
use crate::squads::MemberOf;

/// One of a side's outriders, on its body.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct Outrider;

/// How fast a body walks to its place: an outrider's pace, or a walk.
pub(crate) fn walk_of(outrider: bool) -> f32 {
    match outrider {
        true => array::outriding().walk,
        false => rareicon_world::sheet::WALK_SPEED,
    }
}

/// How much faster than an army a march of `squads` goes: an outrider's pace
/// only when every squad on it rides out, or the rest are left behind.
pub(super) fn march_pace(mut squads: impl Iterator<Item = u8>) -> f32 {
    match squads.all(array::rides_out) {
        true => array::outriding().walk / rareicon_world::sheet::WALK_SPEED,
        false => 1.0,
    }
}

/// A soldier just mustered.
type Mustered = (Entity, &'static Soldier, &'static mut Health);

/// Makes outriders of the soldiers mustered in a squad that rides out.
pub(super) fn mount(
    mut soldiers: Query<Mustered, (Added<Soldier>, Without<General>)>,
    mut commands: Commands,
) {
    let share = array::outriding().health;
    for (body, soldier, mut health) in &mut soldiers {
        if !array::rides_out(soldier.squad) {
            continue;
        }
        let most = (f32::from(health.max) * share).round().max(1.0) as u16;
        *health = Health::full(most);
        commands.entity(body).insert(Outrider);
    }
}

/// The outrider squads, by side and number, that take the fight before them.
#[derive(Resource, Default, Debug)]
pub(crate) struct Taking(HashSet<(u8, u8)>);

/// Whether `side`'s squad `number` may start a fight: any squad but an
/// outrider's, and one of those only while it takes the fight.
pub(super) fn starts(taking: Option<&Taking>, side: u8, number: u8) -> bool {
    !array::rides_out(number) || taking.is_some_and(|taking| taking.0.contains(&(side, number)))
}

/// An outrider as weighing a fight reads it.
type Rider = (
    Entity,
    &'static Soldier,
    &'static Position,
    &'static MemberOf,
    &'static Headway,
    &'static mut Conduct,
);

/// Weighs each outrider squad's odds against every foe within its reach, and
/// lets an outrider fight only as docs/battledb's outrider row has it: its
/// squad taking the fight, its commander ordering one, or struck where it
/// cannot get away.
pub(super) fn weigh(
    time: Res<Time<Fixed>>,
    mut landed: MessageReader<Landed>,
    bodies: Query<(&Soldier, &Position, &Health), Up>,
    regiments: Query<&Regiment>,
    mut riders: Query<Rider, (With<Outrider>, Up)>,
    mut struck: Local<EntityHashMap<f32>>,
    mut taking: ResMut<Taking>,
) {
    let rule = array::outriding();
    let now = time.elapsed_secs();
    for blow in landed.read() {
        if blow.from != blow.on && riders.contains(blow.on) {
            struck.insert(blow.on, now);
        }
    }
    struck.retain(|_, at| now - *at <= rule.struck_for);

    let mut middles: HashMap<(u8, u8), (Vec2, f32)> = HashMap::default();
    for (_, soldier, at, ..) in &riders {
        let (sum, count) = middles.entry((soldier.side, soldier.squad)).or_default();
        *sum += at.0;
        *count += 1.0;
    }
    taking.0.clear();
    for ((side, number), (sum, count)) in middles {
        let middle = sum / count;
        let reach = array::reach_of(number);
        let (mut odds, mut left, mut whole) = (Odds::default(), 0_u32, 0_u32);
        for (soldier, at, health) in &bodies {
            if at.0.distance(middle) > reach {
                continue;
            }
            if soldier.side != side {
                odds.theirs = odds.theirs.saturating_add(1);
                left += u32::from(health.current);
                whole += u32::from(health.max);
            } else if array::rides_out(soldier.squad) {
                odds.ours = odds.ours.saturating_add(1);
            }
        }
        odds.left = left as f32 / whole.max(1) as f32;
        if rule.takes_fight(odds, false) {
            taking.0.insert((side, number));
        }
    }

    for (rider, soldier, _, member, headway, mut conduct) in &mut riders {
        let riding = matches!(conduct.goal, Goal::March(_)) && headway.gave_up_on().is_none();
        let cornered = struck.contains_key(&rider) && !riding;
        let ordered = regiments
            .get(member.0)
            .is_ok_and(|regiment| matches!(regiment.word, Word::Attack(_)));
        let takes = ordered
            || starts(Some(&taking), soldier.side, soldier.squad)
            || rule.takes_fight(Odds::default(), cornered);
        let can = match takes {
            true => conduct.can.union(Can::FIGHT),
            false => conduct.can.without(Can::FIGHT),
        };
        if conduct.can != can {
            conduct.can = can;
        }
    }
}

/// What one outrider squad sees of the enemy.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sight {
    foes: u16,
    sum: Vec2,
}

/// What a squad last told its commander, and when.
#[derive(Clone, Copy, Debug)]
pub(super) struct Told {
    foes: u16,
    at: f32,
}

/// Whether a squad that sees `foes` now, and told `told` before, tells again
/// at `now`: as a sighting begins, and while it grows no more than once every
/// docs/battledb's `tells_every`. One that sees nothing is ready to tell the
/// next at once.
fn tells(told: &mut Option<Told>, foes: u16, now: f32) -> bool {
    if foes == 0 {
        *told = None;
        return false;
    }
    let due = match *told {
        None => true,
        Some(was) => foes > was.foes && now - was.at >= array::outriding().tells_every,
    };
    if due {
        *told = Some(Told { foes, at: now });
    }
    due
}

/// An outrider as its squad's eyes.
type Eyes = (&'static Soldier, &'static Position);

/// Somebody an outrider may see.
type Seen = (&'static Soldier, &'static Position, &'static SeenBy);

type Up = (Without<Fallen>, Without<Downed>);

/// Each outrider squad's report, by side: how many of the enemy on their feet
/// it sees, and the middle of them. Only bodies its side is marked as seeing,
/// so a report never tells a commander of one it was not sent.
fn sightings(
    eyes: &Query<Eyes, (With<Outrider>, Up)>,
    seen: &Query<Seen, Up>,
    dusk: f32,
) -> HashMap<(u8, u8), Sight> {
    let mut sights: HashMap<(u8, u8), Sight> = HashMap::default();
    for (foe, there, by) in seen {
        let cover = rareicon_world::rule::cover_share(there.0);
        let mut counted = [0_u8; SIDES as usize];
        for (eye, at) in eyes {
            let side = usize::from(eye.side);
            if eye.side == foe.side || !by.by(eye.side) || side >= counted.len() {
                continue;
            }
            let bit = 1 << (eye.squad % 8);
            let reach = array::reach_of(eye.squad) * dusk * cover;
            if counted[side] & bit != 0 || at.0.distance_squared(there.0) > reach * reach {
                continue;
            }
            counted[side] |= bit;
            let sight = sights.entry((eye.side, eye.squad)).or_default();
            sight.foes = sight.foes.saturating_add(1);
            sight.sum += there.0;
        }
    }
    sights
}

/// What a side's outriders have told it, kept past the moment of telling:
/// the squads that see the enemy now, and where each side was last told of
/// them. The marshal looks once in six seconds and a message lasts two
/// frames, so it reads this and not the reports themselves.
#[derive(Resource, Default, Debug)]
pub(crate) struct Heard {
    seeing: HashSet<(u8, u8)>,
    told_of: [Option<Vec2>; SIDES as usize],
}

impl Heard {
    /// Where `side` was last told the enemy stands, forgotten once read.
    pub(super) fn take(&mut self, side: u8) -> Option<Vec2> {
        self.told_of.get_mut(usize::from(side))?.take()
    }
}

/// Every outrider squad's report that is due, by side, oldest squad first.
#[allow(clippy::too_many_arguments)]
pub(super) fn reports(
    time: Res<Time>,
    hours: Option<Res<crate::hours::Hours>>,
    sky: Option<Res<mmorpg_net::dim2::Sky>>,
    eyes: Query<Eyes, (With<Outrider>, Up)>,
    seen: Query<Seen, Up>,
    mut told: Local<HashMap<(u8, u8), Told>>,
    mut heard: MessageWriter<Reported>,
    mut kept: Option<ResMut<Heard>>,
) {
    let now = crate::combat::now_of(hours.as_deref());
    let weather = mmorpg_net::dim2::Sky::over(sky.as_deref(), now);
    let dusk = rareicon_world::rule::sight_share(now.clock())
        * rareicon_world::weather::sight_share_at(weather, now);
    let sights = sightings(&eyes, &seen, dusk);
    if let Some(kept) = kept.as_deref_mut() {
        kept.seeing.clear();
        kept.seeing.extend(
            sights
                .iter()
                .filter(|(_, sight)| sight.foes > 0)
                .map(|(key, _)| *key),
        );
    }
    let seconds = time.elapsed_secs();
    let squads = (0..SIDES).flat_map(|side| {
        (0..array::squads())
            .filter(|squad| array::rides_out(*squad))
            .map(move |squad| (side, squad))
    });
    for key in squads {
        let sight = sights.get(&key).copied().unwrap_or_default();
        let mut was = told.get(&key).copied();
        let due = tells(&mut was, sight.foes, seconds);
        match was {
            Some(was) => told.insert(key, was),
            None => told.remove(&key),
        };
        if due {
            let at = sight.sum / f32::from(sight.foes);
            if let Some(slot) = kept
                .as_deref_mut()
                .and_then(|kept| kept.told_of.get_mut(usize::from(key.0)))
            {
                *slot = Some(at);
            }
            heard.write(Reported {
                side: key.0,
                sighting: WarSighting {
                    squad: key.1,
                    foes: sight.foes,
                    at,
                },
            });
        }
    }
}

/// Turns a march of outriders home the moment one of its squads sees the
/// enemy: they went to look, and what they found is told already. One that
/// reaches its goal unseeing turns home there, in `advance_banners`.
pub(super) fn turn_back(
    heard: Res<Heard>,
    mut banners: Query<(Entity, &mut Banner)>,
    mut regiments: Query<Commanded>,
) {
    for (_, mut banner) in &mut banners {
        let side = banner.side;
        let sees = banner
            .squads
            .iter()
            .any(|(squad, _)| heard.seeing.contains(&(side, *squad)));
        if sees && let Some(home) = banner.home.take() {
            ride_home(&mut banner, home, &mut regiments);
        }
    }
}

/// Puts `banner` on its way back to `home`, its marches after this one
/// dropped, and riding past whatever it meets.
pub(super) fn ride_home(banner: &mut Banner, home: Vec2, regiments: &mut Query<Commanded>) {
    let shape = banner.shape;
    banner.then.clear();
    banner.then.push(Leg {
        goal: home,
        shape,
        turns_to: None,
        engages: false,
        foe: None,
    });
    banner.halted = false;
    next_leg(banner, regiments);
    banner.sent_from = Vec2::INFINITY;
}

/// Where a march of `squads` setting out from `army` rides back to: there,
/// when every squad on it rides out and it walks no round.
pub(super) fn home_of(
    mut squads: impl Iterator<Item = u8>,
    army: Vec2,
    round: bool,
) -> Option<Vec2> {
    (!round && squads.all(array::rides_out)).then_some(army)
}

/// A report for `side`'s commander.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub(super) struct Reported {
    side: u8,
    sighting: WarSighting,
}

/// Sends each report to the commander of its side, and to nobody else.
pub(super) fn tell(
    mut heard: MessageReader<Reported>,
    mut links: Query<(&Commander, &mut MessageSender<WarSighting>)>,
) {
    for report in heard.read() {
        for (commander, mut sender) in &mut links {
            if commander.side == report.side {
                sender.send::<GameChannel>(report.sighting);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigate::NavSet;
    use crate::war::field;
    use crate::war::tests::{
        banner, battle, enrolled, fighter, goal, march, regiment, set_off, soldier, tick,
        walk_banners, word,
    };
    use crate::war::{front_of, marshal};
    use bevy::ecs::system::RunSystemOnce;
    use mmorpg_net::dim2::March;

    /// A war's field with outriders weighing their fights.
    fn riding() -> App {
        let mut app = battle();
        app.init_resource::<Taking>()
            .add_systems(FixedUpdate, weigh.before(NavSet::Decide));
        app
    }

    /// One of `side`'s outriders, on its feet at `at`.
    fn rider(app: &mut App, side: u8, at: Vec2) -> Entity {
        let who = fighter(app, side, array::squads() - 1, at);
        app.world_mut().entity_mut(who).insert(Outrider);
        who
    }

    /// One of `side`'s line who stands by, at `share` of its health.
    fn bystander(app: &mut App, side: u8, at: Vec2, share: f32) -> Entity {
        let foe = fighter(app, side, 0, at);
        let mut world = app.world_mut().entity_mut(foe);
        world.get_mut::<Conduct>().unwrap().can = Can::empty();
        let mut health = world.get_mut::<Health>().unwrap();
        health.current = (f32::from(health.max) * share) as u16;
        foe
    }

    fn whole(app: &App, who: Entity) -> bool {
        let health = app.world().get::<Health>(who).unwrap();
        health.current == health.max
    }

    #[test]
    fn an_outrider_in_reach_of_an_even_foe_does_not_swing_and_keeps_riding() {
        let mut app = riding();
        let here = field();
        let riders = [
            rider(&mut app, 0, here),
            rider(&mut app, 0, here + Vec2::Y * 16.0),
        ];
        let foes = [
            bystander(&mut app, 1, here + Vec2::X * 16.0, 1.0),
            bystander(&mut app, 1, here + Vec2::new(16.0, 16.0), 1.0),
        ];
        tick(&mut app, 60);
        for rider in riders {
            assert!(
                !matches!(goal(&app, rider), Goal::Fight(_)),
                "an outrider started a fight"
            );
        }
        assert!(foes.iter().all(|foe| whole(&app, *foe)), "it swung");

        let mut world = World::new();
        world.init_resource::<Time<Fixed>>();
        world.init_resource::<Messages<Landed>>();
        world.init_resource::<Taking>();
        let world = &mut world;
        let ours = regiment(world, 0, array::squads() - 1, here);
        let body = enrolled(world, ours, 0, here);
        world.entity_mut(body).insert((Outrider, Health::full(100)));
        let order = March {
            squads: vec![array::squads() - 1],
            to: here + Vec2::new(900.0, 0.0),
            engages: true,
            ..march()
        };
        set_off(world, order, Some(Commander { side: 0 }));
        let near = here + Vec2::X * 100.0;
        let theirs = regiment(world, 1, 2, near);
        let foe = enrolled(world, theirs, 0, near);
        world.entity_mut(foe).insert(Health::full(100));
        world.run_system_once(weigh).unwrap();
        world.run_system_once(super::super::meet).unwrap();
        assert!(!banner(world).unwrap().halted, "it stopped for an even foe");
        assert_eq!(word(world, ours), Word::Stand);
        assert!(matches!(
            world.get::<Conduct>(body).unwrap().goal,
            Goal::March(_)
        ));
    }

    #[test]
    fn an_outrider_struck_where_it_cannot_get_away_fights_back() {
        let mut app = riding();
        let here = field();
        let ours = rider(&mut app, 0, here);
        let theirs = fighter(&mut app, 1, 0, here + Vec2::X * 16.0);
        tick(&mut app, 1);
        assert_eq!(goal(&app, ours), Goal::Idle, "it started the fight");
        for _ in 0..300 {
            tick(&mut app, 1);
            if !whole(&app, theirs) {
                break;
            }
        }
        assert!(!whole(&app, ours), "it was never struck");
        assert_eq!(goal(&app, ours), Goal::Fight(theirs));
        assert!(!whole(&app, theirs), "it never fought back");
    }

    #[test]
    fn outriders_that_clearly_outnumber_a_lone_or_weakened_foe_take_the_fight() {
        let rule = array::outriding();
        let enough = |theirs: f32| (rule.outnumbers * theirs).ceil() as usize;
        let field = field();
        let ring = |n: usize| field + Vec2::from_angle(n as f32) * 20.0;

        let mut app = riding();
        let lone = bystander(&mut app, 1, field, 1.0);
        let riders: Vec<Entity> = (0..enough(1.0))
            .map(|n| rider(&mut app, 0, ring(n)))
            .collect();
        tick(&mut app, 60);
        for rider in &riders {
            assert_eq!(goal(&app, *rider), Goal::Fight(lone), "a lone foe let be");
        }
        assert!(!whole(&app, lone), "nobody swung at it");

        for (share, takes) in [(rule.weakened, true), (1.0, false)] {
            let mut app = riding();
            let foes: Vec<Entity> = (0..2)
                .map(|n| bystander(&mut app, 1, field + Vec2::X * 8.0 * n as f32, share))
                .collect();
            let riders: Vec<Entity> = (0..enough(2.0))
                .map(|n| rider(&mut app, 0, ring(n)))
                .collect();
            tick(&mut app, 60);
            let fought = riders
                .iter()
                .filter(|rider| matches!(goal(&app, **rider), Goal::Fight(_)))
                .count();
            assert_eq!(fought > 0, takes, "at {share} of their health");
            assert_eq!(foes.iter().all(|foe| whole_at(&app, *foe, share)), !takes);
        }
    }

    fn whole_at(app: &App, who: Entity, share: f32) -> bool {
        let health = app.world().get::<Health>(who).unwrap();
        health.current == (f32::from(health.max) * share) as u16
    }

    #[test]
    fn a_side_rides_out_its_last_squads_and_no_general() {
        let riding = array::outriding();
        let out: Vec<u8> = (0..array::squads())
            .filter(|n| array::rides_out(*n))
            .collect();
        assert_eq!(out.len(), usize::from(riding.squads));
        assert!(!out.is_empty(), "docs/battledb sends no outriders");
        assert_eq!(out.last(), Some(&(array::squads() - 1)));
        assert!(!(0..array::generals()).any(|nth| array::rides_out(array::number_of(nth))));
        assert!(array::reach_of(out[0]) > array::reach_of(0));
        assert!(riding.walk > rareicon_world::sheet::WALK_SPEED);
        assert!(riding.health < 1.0);
    }

    #[test]
    fn an_outrider_is_weaker_than_the_soldier_it_was_mustered_as() {
        let mut app = App::new();
        app.add_systems(Update, mount);
        let squad = array::squads() - 1;
        let rider = app
            .world_mut()
            .spawn((Soldier { side: 0, squad }, Health::full(100)))
            .id();
        let soldier = app
            .world_mut()
            .spawn((Soldier { side: 0, squad: 0 }, Health::full(100)))
            .id();
        app.update();
        let world = app.world();
        assert!(world.get::<Outrider>(rider).is_some());
        assert!(world.get::<Outrider>(soldier).is_none());
        assert!(world.get::<Health>(rider).unwrap().max < 100);
        assert_eq!(world.get::<Health>(soldier).unwrap().max, 100);
    }

    #[test]
    fn a_march_of_outriders_alone_goes_faster_than_one_with_the_line() {
        let last = array::squads() - 1;
        assert!(march_pace([last].into_iter()) > 1.0);
        assert_eq!(march_pace([0, last].into_iter()), 1.0);
        assert!(walk_of(true) > walk_of(false));
    }

    #[test]
    fn a_sighting_is_told_as_it_begins_and_again_only_as_it_grows_in_time() {
        let every = array::outriding().tells_every;
        let mut told = None;
        assert!(!tells(&mut told, 0, 0.0));
        assert!(tells(&mut told, 3, 1.0), "a new sighting went untold");
        assert!(
            !tells(&mut told, 3, 1.0 + every * 2.0),
            "the same told twice"
        );
        assert!(
            !tells(&mut told, 5, 1.0 + every / 2.0),
            "told again too soon"
        );
        assert!(
            tells(&mut told, 5, 1.0 + every),
            "a grown sighting went untold"
        );
        assert!(!tells(&mut told, 0, 1.0 + every));
        assert!(
            tells(&mut told, 1, 1.0 + every),
            "a fresh one after none waited"
        );
    }

    /// Run on the bodies of `app`, with sight by day.
    fn sights(app: &mut App) -> HashMap<(u8, u8), Sight> {
        app.world_mut()
            .run_system_once(
                |eyes: Query<Eyes, (With<Outrider>, Up)>, seen: Query<Seen, Up>| {
                    sightings(&eyes, &seen, 1.0)
                },
            )
            .unwrap()
    }

    #[test]
    fn an_outrider_counts_only_the_enemy_its_side_is_sent() {
        let mut app = App::new();
        let squad = array::squads() - 1;
        let at = Vec2::new(8.0, 8.0);
        app.world_mut().spawn((
            Outrider,
            Soldier { side: 0, squad },
            Position(at),
            SeenBy(0),
        ));
        let near = at + Vec2::X * (array::sighting().reach + 40.0);
        assert!(near.distance(at) < array::reach_of(squad));
        let seen = app
            .world_mut()
            .spawn((Soldier { side: 1, squad: 0 }, Position(near), SeenBy(1)))
            .id();
        app.world_mut().spawn((
            Soldier { side: 1, squad: 1 },
            Position(near + Vec2::Y),
            SeenBy(0),
        ));
        app.world_mut().spawn((
            Soldier { side: 1, squad: 2 },
            Position(at + Vec2::X * (array::reach_of(squad) + 40.0)),
            SeenBy(1),
        ));
        let told = sights(&mut app);
        let sight = told.get(&(0, squad)).copied().unwrap_or_default();
        assert_eq!(
            sight.foes, 1,
            "it counted one its side was not sent, or missed one"
        );
        assert_eq!(sight.sum, near);
        assert!(!told.contains_key(&(1, squad)));

        app.world_mut()
            .entity_mut(seen)
            .insert(Downed::at(Default::default()));
        let told = sights(&mut app);
        assert!(!told.contains_key(&(0, squad)), "it counted one down");
    }

    #[test]
    fn a_foe_just_in_an_outrider_s_reach_goes_unreported_after_dark_and_in_a_fog() {
        use rareicon_world::weather::{Sky, Weather};
        let squad = array::squads() - 1;
        // Far from the woods other tests lay, so the open's reach is the one.
        let at = Vec2::new(-90_000.0, 70_000.0);
        let there = at + Vec2::X * (array::reach_of(squad) - 1.0);
        assert_eq!(rareicon_world::rule::cover_share(there), 1.0);
        let reported = |days: f64, weather: Weather| {
            let mut app = App::new();
            app.init_resource::<Time>()
                .add_message::<Reported>()
                .insert_resource(mmorpg_net::dim2::Sky(Sky::Held(weather)))
                .insert_resource(crate::hours::Hours(rareicon_world::WorldTime::from_days(
                    days,
                )));
            app.world_mut().spawn((
                Outrider,
                Soldier { side: 0, squad },
                Position(at),
                SeenBy(0),
            ));
            app.world_mut()
                .spawn((Soldier { side: 1, squad: 0 }, Position(there), SeenBy(1)));
            app.world_mut().run_system_once(reports).unwrap();
            let messages = app.world().resource::<Messages<Reported>>();
            messages
                .get_cursor()
                .read(messages)
                .any(|report| report.side == 0 && report.sighting.foes == 1)
        };
        assert!(reported(3.5, Weather::Clear), "not even at a clear noon");
        assert!(!reported(3.0, Weather::Clear), "reported at midnight");
        assert!(!reported(3.5, Weather::Fog), "reported through the fog");
    }

    /// One of `side`'s outrider squads of one rider standing at `at`, sent
    /// to `to`.
    fn sent_out(to: Vec2, at: Vec2) -> (World, Entity) {
        let squad = array::squads() - 1;
        let mut world = World::new();
        let led = regiment(&mut world, 0, squad, at);
        enrolled(&mut world, led, 0, at);
        let order = March {
            squads: vec![squad],
            to,
            ..march()
        };
        set_off(&mut world, order, Some(Commander { side: 0 }));
        (world, led)
    }

    #[test]
    fn outriders_sent_out_turn_home_on_their_first_sighting() {
        let home = field();
        let (mut world, _) = sent_out(home + Vec2::X * 1200.0, home);
        world.init_resource::<Heard>();
        world.run_system_once(turn_back).unwrap();
        let out = banner(&mut world).unwrap();
        assert!(out.goal.distance(home) > 600.0, "turned with nothing seen");

        let squad = array::squads() - 1;
        world.resource_mut::<Heard>().seeing.insert((0, squad));
        world.run_system_once(turn_back).unwrap();
        let back = banner(&mut world).unwrap();
        assert_eq!(back.goal, home, "it rode on past what it saw");
        assert!(back.then.is_empty() && back.home.is_none());
        assert!(!back.engages, "it would stop for what it meets going home");
    }

    #[test]
    fn outriders_that_reach_their_spot_unseeing_ride_home() {
        let home = field();
        let (mut world, led) = sent_out(home + Vec2::X * 1200.0, home);
        let past = array::marching().waits + 1.0;
        let mut turned = false;
        for _ in 0..64 {
            let Some(under) = banner(&mut world) else {
                break;
            };
            turned |= under.goal == home;
            walk_banners(&mut world, past);
        }
        assert!(turned, "it never turned for home");
        assert!(banner(&mut world).is_none(), "it never got home");
        let anchor = world.get::<Regiment>(led).unwrap().anchor;
        assert!(anchor.distance(home) < array::lining().across, "{anchor}");
    }

    #[test]
    fn only_a_march_of_outriders_alone_rides_home() {
        let last = array::squads() - 1;
        let at = Vec2::new(5.0, 7.0);
        assert_eq!(home_of([last].into_iter(), at, false), Some(at));
        assert_eq!(home_of([0, last].into_iter(), at, false), None);
        assert_eq!(home_of([last].into_iter(), at, true), None, "a round");
    }

    #[test]
    fn under_the_fog_the_marshal_marches_on_a_horde_only_its_outriders_saw() {
        let mut world = World::new();
        world.spawn(Commander { side: 1 });
        let mut rooms = lightyear::prelude::RoomAllocator::default();
        world.insert_resource(crate::sight::SideRooms::allocate(&mut rooms));
        let ours = regiment(&mut world, 0, 2, front_of(field(), 0));
        let horde = field() + Vec2::new(0.0, 900.0);
        regiment(&mut world, 1, 4, horde);
        soldier(&mut world, 1, 4, horde);
        let mut heard = Heard::default();
        heard.told_of[0] = Some(horde);
        world.insert_resource(heard);
        world.run_system_once(marshal).unwrap();
        let regiment = *world.get::<Regiment>(ours).unwrap();
        assert_eq!(regiment.word, Word::Stand, "it went for a foe unseen");
        assert!(
            regiment.anchor.distance(horde) < f32::from(array::squads()) * array::lining().across,
            "it did not march on the reported horde: {}",
            regiment.anchor
        );
        assert!(
            world.resource::<Heard>().told_of[0].is_none(),
            "the report was read twice"
        );
    }
}
