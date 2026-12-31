//! Lines a commander draws for squads to walk round and round: a standing
//! order, held on the banner that walks it, so it goes on with nobody
//! watching and ends only when its squads are told something else.

use std::sync::Arc;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Beat, BeatKind, March, StopLost};
use rareicon_world::array;
use rareicon_world::beat;

use super::borders::Border;
use super::outposts::Outpost;
use super::{Banner, Commanded, Commander, Leg, Ranks, deaf, each_once, field, obey};
use crate::view::held;

/// The line a banner walks round once its marches run out.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Round {
    kind: BeatKind,
    stops: Arc<[Vec2]>,
    /// The outpost each stop is, if any, by number; none past its end.
    posts: Arc<[Option<u8>]>,
    /// Outposts of its stops its commander has been told are lost.
    told: Vec<u8>,
    /// The stop it goes to next.
    next: usize,
    /// The border it keeps a stretch of, if it is one.
    keeps: Option<Entity>,
    /// Seconds it holds at each stop, and has held at this one.
    stays: f32,
    stayed: f32,
}

impl Round {
    pub(super) fn kind(&self) -> BeatKind {
        self.kind
    }

    pub(super) fn keeps(&self) -> Option<Entity> {
        self.keeps
    }

    /// Whether a squad on it stops for a foe it meets and goes on once it is
    /// beaten.
    fn engages(&self) -> bool {
        match self.kind {
            BeatKind::Patrol | BeatKind::Route => true,
            // Its keepers walk on past a foe: the border sends one at it.
            BeatKind::Border => false,
        }
    }
}

/// Puts `banner`, at the end of its marches, on to the next stop of its round
/// once it has held there as long as its round holds: whether it is still
/// holding, already stood at the stop. A stop at an outpost its side has lost,
/// by `holders` of each outpost, is gone past, and its commander told once in
/// `told`; a round left with too few stops its side holds is held where it is
/// until one is taken back.
pub(super) fn go_round(
    banner: &mut Banner,
    seconds: f32,
    holders: &HashMap<u8, u8>,
    told: &mut Vec<(u8, StopLost)>,
) -> bool {
    let (shape, side) = (banner.shape, banner.side);
    let squads: Vec<u8> = banner.squads.iter().map(|(squad, _)| *squad).collect();
    let Some(round) = banner.round.as_mut() else {
        return false;
    };
    if round.stayed < round.stays {
        let first = round.stayed == 0.0;
        round.stayed += seconds;
        return !first;
    }
    let posts = round.posts.clone();
    let lost = |nth: usize| {
        posts
            .get(nth)
            .copied()
            .flatten()
            .filter(|post| holders.get(post) != Some(&side))
    };
    round.told.retain(|post| holders.get(post) != Some(&side));
    for post in (0..round.stops.len()).filter_map(lost) {
        if !round.told.contains(&post) {
            round.told.push(post);
            told.extend(squads.iter().map(|squad| {
                let lost = StopLost {
                    squad: *squad,
                    outpost: post,
                };
                (side, lost)
            }));
        }
    }
    let count = round.stops.len();
    let held = (0..count).filter(|nth| lost(*nth).is_none()).count();
    if held < round.kind.least() {
        return true;
    }
    round.stayed = 0.0;
    while lost(round.next).is_some() {
        round.next = (round.next + 1) % count;
    }
    let goal = round.stops[round.next];
    round.next = (round.next + 1) % count;
    let engages = round.engages();
    banner.then.push(Leg {
        goal,
        shape,
        turns_to: None,
        engages,
        foe: None,
    });
    false
}

/// Sets `beat`'s squads of `side` on the line it draws.
#[allow(clippy::too_many_arguments)]
pub(super) fn walk(
    beat: &Beat,
    side: u8,
    outposts: &[Outpost],
    soldiers: &mut Query<Ranks>,
    regiments: &mut Query<Commanded>,
    banners: &mut Query<(Entity, &mut Banner)>,
    commands: &mut Commands,
) {
    let Some(named) = named(beat, side, outposts) else {
        return;
    };
    let middle = field();
    let points = beat.stops.iter().filter_map(|point| held(*point, middle));
    let drawn: Vec<(Vec2, Option<u8>)> = named
        .into_iter()
        .chain(points.map(|point| (point, None)))
        .collect();
    let Some(line) = beat::heard_by(beat.kind, &drawn, |(at, _)| *at) else {
        return;
    };
    let stops: Arc<[Vec2]> = line.iter().map(|(at, _)| array::open_near(*at)).collect();
    let posts: Arc<[Option<u8>]> = line.iter().map(|(_, post)| *post).collect();
    let mut squads = beat.squads.clone();
    each_once(&mut squads);
    let mut set_off = |squads: Vec<u8>,
                       to: Vec2,
                       round: Round,
                       regiments: &mut Query<Commanded>,
                       commands: &mut Commands| {
        let order = March {
            squads,
            to,
            queued: false,
            shape: array::Shape::Line,
            facing: None,
            engages: round.engages(),
            foe: None,
        };
        obey(
            &order,
            Some(&Commander { side }),
            soldiers,
            regiments,
            banners,
            commands,
            Some(round),
        );
    };
    match beat.kind {
        BeatKind::Patrol => set_off(
            squads,
            stops[0],
            Round {
                kind: beat.kind,
                stops: stops.clone(),
                posts: posts.clone(),
                told: Vec::new(),
                next: 1 % stops.len(),
                keeps: None,
                stays: 0.0,
                stayed: 0.0,
            },
            regiments,
            commands,
        ),
        BeatKind::Border => {
            let deaf = deaf(regiments, side);
            let mut keepers: Vec<(u8, f32)> = regiments
                .iter()
                .filter(|(one, _)| {
                    one.side == side
                        && squads.contains(&one.squad)
                        && !deaf.get(usize::from(one.squad)).copied().unwrap_or(true)
                })
                .map(|(one, _)| (one.squad, beat::along(&stops, one.point)))
                .collect();
            if keepers.is_empty() {
                return;
            }
            // Stretches go out along the line to squads in the order they
            // stand along it, so none crosses another to reach its own.
            keepers.sort_by(|one, other| one.1.total_cmp(&other.1).then(one.0.cmp(&other.0)));
            let border = commands.spawn(Border::drawn(side, &stops)).id();
            let stretches = beat::sections(&stops, keepers.len());
            for ((squad, _), stretch) in keepers.into_iter().zip(stretches) {
                let walked: Arc<[Vec2]> = beat::there_and_back(&stretch)
                    .into_iter()
                    .map(array::open_near)
                    .collect();
                let round = Round {
                    kind: beat.kind,
                    next: 1 % walked.len(),
                    stops: walked,
                    posts: Arc::from([]),
                    told: Vec::new(),
                    keeps: Some(border),
                    stays: 0.0,
                    stayed: 0.0,
                };
                let to = round.stops[0];
                set_off(vec![squad], to, round, regiments, commands);
            }
        }
        BeatKind::Route => {
            let deaf = deaf(regiments, side);
            let squads: Vec<u8> = squads
                .into_iter()
                .filter(|squad| {
                    !deaf.get(usize::from(*squad)).copied().unwrap_or(true)
                        && regiments
                            .iter()
                            .any(|(one, _)| one.side == side && one.squad == *squad)
                })
                .collect();
            let starts = beat::spaced(&stops, squads.len());
            for (squad, (start, next)) in squads.into_iter().zip(starts) {
                let round = Round {
                    kind: beat.kind,
                    stops: stops.clone(),
                    posts: posts.clone(),
                    told: Vec::new(),
                    next,
                    keeps: None,
                    stays: beat::beating().stays,
                    stayed: 0.0,
                };
                set_off(
                    vec![squad],
                    array::open_near(start),
                    round,
                    regiments,
                    commands,
                );
            }
        }
    }
}

/// Where each outpost `beat` names stands, by number, if its line may name
/// them: only a route, and only outposts `side` holds, each once. None if it
/// names one it may not, which refuses the whole line.
fn named(beat: &Beat, side: u8, outposts: &[Outpost]) -> Option<Vec<(Vec2, Option<u8>)>> {
    if beat.kind != BeatKind::Route && !beat.outposts.is_empty() {
        return None;
    }
    let mut named: Vec<(Vec2, Option<u8>)> = Vec::new();
    for nth in &beat.outposts {
        let outpost = outposts
            .iter()
            .find(|one| one.nth == *nth && one.side == side)?;
        if !named.iter().any(|(_, one)| *one == Some(*nth)) {
            named.push((outpost.at, Some(*nth)));
        }
    }
    Some(named)
}

/// Each outpost's holder, by its number.
pub(super) fn holders<'a>(outposts: impl Iterator<Item = &'a Outpost>) -> HashMap<u8, u8> {
    outposts.map(|one| (one.nth, one.side)).collect()
}

/// Tells each commander of a stop their routes lost.
pub(super) fn tell(
    told: Vec<(u8, StopLost)>,
    links: &mut Query<(&Commander, &mut MessageSender<StopLost>)>,
) {
    for (side, lost) in told {
        for (commander, mut sender) in links.iter_mut() {
            if commander.side == side {
                sender.send::<GameChannel>(lost);
            }
        }
    }
}

pub(super) fn heard(
    mut links: Query<(&mut MessageReceiver<Beat>, Option<&Commander>)>,
    outposts: Query<&Outpost>,
    mut soldiers: Query<Ranks>,
    mut regiments: Query<Commanded>,
    mut banners: Query<(Entity, &mut Banner)>,
    mut commands: Commands,
) {
    let outposts: Vec<Outpost> = outposts.iter().copied().collect();
    for (mut link, commander) in &mut links {
        for beat in link.receive() {
            if let Some(commander) = commander {
                walk(
                    &beat,
                    commander.side,
                    &outposts,
                    &mut soldiers,
                    &mut regiments,
                    &mut banners,
                    &mut commands,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use mmorpg_net::dim2::{Position, SquadDoing};

    use super::super::tests::{
        arrive, banner, march, post, regiment, set_off, soldier, walk_banners,
    };
    use super::super::{Regiment, WarOrder, WarWord, carry, doing, enlist};
    use super::*;
    use mmorpg_net::dim2::StopLost;

    fn drew(world: &mut World, beat: Beat, side: u8) {
        world
            .run_system_once(
                move |outposts: Query<&Outpost>,
                      mut soldiers: Query<Ranks>,
                      mut regiments: Query<Commanded>,
                      mut banners: Query<(Entity, &mut Banner)>,
                      mut commands: Commands| {
                    let outposts: Vec<Outpost> = outposts.iter().copied().collect();
                    walk(
                        &beat,
                        side,
                        &outposts,
                        &mut soldiers,
                        &mut regiments,
                        &mut banners,
                        &mut commands,
                    );
                },
            )
            .unwrap();
        world.flush();
    }

    /// Walks every banner on, its body kept at its place, until its goal is
    /// `stop`, or panics.
    fn walks_to(world: &mut World, body: Entity, stop: Vec2) {
        for _ in 0..400 {
            if banner(world).is_some_and(|on| on.goal.distance(stop) < 1.0) {
                return;
            }
            let at = post(world, body);
            world.get_mut::<Position>(body).unwrap().0 = at;
            walk_banners(world, 0.5);
        }
        panic!("it never set off for {stop}");
    }

    fn square(here: Vec2) -> Vec<Vec2> {
        [(300.0, 0.0), (300.0, 300.0), (0.0, 300.0)]
            .into_iter()
            .map(|(x, y)| array::open_near(here + Vec2::new(x, y)))
            .collect()
    }

    #[test]
    fn a_squad_told_to_patrol_walks_its_beat_until_told_otherwise() {
        let here = field();
        let mut world = World::new();
        let led = regiment(&mut world, 0, 1, here);
        let body = soldier(&mut world, 0, 1, here);
        let stops = square(here);
        let beat = Beat {
            squads: vec![1],
            stops: stops.clone(),
            kind: BeatKind::Patrol,
            outposts: Vec::new(),
        };
        drew(&mut world, beat, 0);
        let on = banner(&mut world).expect("a patrol raised no banner");
        assert_eq!(on.goal, stops[0]);
        let regiment = *world.get::<Regiment>(led).unwrap();
        assert_eq!(
            doing(&regiment, Some(&on)),
            SquadDoing::Beat(BeatKind::Patrol)
        );
        for stop in [stops[1], stops[2], stops[0], stops[1]] {
            walks_to(&mut world, body, stop);
        }

        world
            .run_system_once(
                |mut soldiers: Query<Ranks>,
                 mut regiments: Query<Commanded>,
                 generals: Query<&super::super::General, super::super::Up>,
                 mut banners: Query<(Entity, &mut Banner)>,
                 mut commands: Commands| {
                    let order = WarOrder {
                        squads: vec![1],
                        word: WarWord::Stop,
                    };
                    carry(
                        &order,
                        0,
                        &mut soldiers,
                        &mut regiments,
                        &generals,
                        &mut banners,
                        &mut commands,
                    );
                },
            )
            .unwrap();
        world.flush();
        assert_eq!(banner(&mut world), None, "a stopped patrol walked on");
    }

    #[test]
    fn a_plain_march_takes_a_squad_off_its_patrol() {
        let here = field();
        let mut world = World::new();
        soldier(&mut world, 0, 1, here);
        let beat = Beat {
            squads: vec![1],
            stops: square(here),
            kind: BeatKind::Patrol,
            outposts: Vec::new(),
        };
        drew(&mut world, beat, 0);
        let to = here - Vec2::X * 600.0;
        set_off(
            &mut world,
            March {
                squads: vec![1],
                to,
                ..march()
            },
            Some(Commander { side: 0 }),
        );
        world.flush();
        let on = banner(&mut world).expect("the march raised no banner");
        assert_eq!((on.goal, on.round), (array::open_near(to), None));
    }

    #[test]
    fn a_plain_march_or_a_stop_takes_a_squad_off_its_route() {
        let here = field();
        let mut world = World::new();
        regiment(&mut world, 0, 1, here);
        soldier(&mut world, 0, 1, here);
        let beat = Beat {
            squads: vec![1],
            stops: square(here),
            kind: BeatKind::Route,
            outposts: Vec::new(),
        };
        drew(&mut world, beat.clone(), 0);
        let to = here - Vec2::X * 600.0;
        set_off(
            &mut world,
            March {
                squads: vec![1],
                to,
                ..march()
            },
            Some(Commander { side: 0 }),
        );
        world.flush();
        let mut banners = world.query::<&Banner>();
        let under: Vec<Banner> = banners.iter(&world).cloned().collect();
        assert_eq!(under.len(), 1, "the route stayed beside the march");
        assert_eq!(
            (under[0].goal, under[0].round.clone()),
            (array::open_near(to), None)
        );

        drew(&mut world, beat, 0);
        assert!(banner(&mut world).is_some_and(|on| on.round.is_some()));
        world
            .run_system_once(
                |mut soldiers: Query<Ranks>,
                 mut regiments: Query<Commanded>,
                 generals: Query<&super::super::General, super::super::Up>,
                 mut banners: Query<(Entity, &mut Banner)>,
                 mut commands: Commands| {
                    let order = WarOrder {
                        squads: vec![1],
                        word: WarWord::Stop,
                    };
                    carry(
                        &order,
                        0,
                        &mut soldiers,
                        &mut regiments,
                        &generals,
                        &mut banners,
                        &mut commands,
                    );
                },
            )
            .unwrap();
        world.flush();
        assert_eq!(banner(&mut world), None, "a stopped route walked on");
    }

    #[test]
    fn a_patrol_with_a_point_short_or_for_the_other_side_moves_nobody() {
        let here = field();
        let mut world = World::new();
        let ours = soldier(&mut world, 0, 1, here);
        let short = Beat {
            squads: vec![1],
            stops: vec![here + Vec2::X * 300.0],
            kind: BeatKind::Patrol,
            outposts: Vec::new(),
        };
        drew(&mut world, short, 0);
        let theirs = Beat {
            squads: vec![1],
            stops: square(here),
            kind: BeatKind::Patrol,
            outposts: Vec::new(),
        };
        drew(&mut world, theirs, 1);
        assert_eq!(banner(&mut world), None);
        assert_eq!(post(&world, ours), here);
    }

    /// A round nobody is near is walked as one in sight: a sleeping body
    /// would stand at a stop while its banner went on without it. Held at a
    /// stop, its body is idle, so only being a soldier keeps it up.
    #[test]
    fn a_round_far_from_everybody_stays_up_at_its_stops_and_walks_on() {
        use crate::conduct::{Conduct, Goal};
        use crate::dormant::{Dormant, DormantPlugin};
        use crate::sight::Standing;
        use mmorpg_net::dim2::Driven;
        let here = field();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, DormantPlugin))
            .init_resource::<crate::hours::Hours>();
        let world = app.world_mut();
        world.spawn((Driven, Standing(IVec2::new(1_000, 1_000))));
        regiment(world, 0, 1, here);
        let body = soldier(world, 0, 1, here);
        world
            .entity_mut(body)
            .insert(Standing(crate::sight::cell_of(here)));
        let beat = Beat {
            squads: vec![1],
            stops: square(here),
            kind: BeatKind::Route,
            outposts: Vec::new(),
        };
        drew(world, beat, 0);
        let mut held = Vec::new();
        for _ in 0..800 {
            let world = app.world_mut();
            let on = banner(world).expect("the route ended");
            if on.at == on.goal && held.last() != Some(&on.goal) {
                world.get_mut::<Conduct>(body).unwrap().goal = Goal::Idle;
                let cell = crate::sight::cell_of(post(world, body));
                world.get_mut::<Standing>(body).unwrap().0 = cell;
                app.world_mut().run_schedule(FixedUpdate);
                app.world_mut().flush();
                let world = app.world();
                assert!(world.get::<Dormant>(body).is_none(), "it slept at a stop");
                held.push(on.goal);
                if held.len() == 3 {
                    return;
                }
            }
            let world = app.world_mut();
            let at = post(world, body);
            world.get_mut::<Position>(body).unwrap().0 = at;
            walk_banners(world, 0.25);
        }
        panic!("it held at {} stops, not 3", held.len());
    }

    /// A patrol is held on the server and not on the link that set it, so a
    /// commander who drops and comes back finds it still walked.
    #[test]
    fn a_patrol_goes_on_while_its_commander_is_gone_and_is_theirs_again_on_return() {
        let here = field();
        let mut world = World::new();
        let (link, _) = arrive(&mut world, 1);
        world.run_system_once(enlist).unwrap();
        let led = regiment(&mut world, 0, 1, here);
        let body = soldier(&mut world, 0, 1, here);
        let stops = square(here);
        let beat = Beat {
            squads: vec![1],
            stops: stops.clone(),
            kind: BeatKind::Patrol,
            outposts: Vec::new(),
        };
        drew(&mut world, beat, 0);
        world.despawn(link);
        for stop in [stops[1], stops[2], stops[0]] {
            walks_to(&mut world, body, stop);
        }

        let (back, _) = arrive(&mut world, 1);
        world.run_system_once(enlist).unwrap();
        world.flush();
        assert_eq!(world.get::<Commander>(back).map(|one| one.side), Some(0));
        let regiment = *world.get::<Regiment>(led).unwrap();
        let on = banner(&mut world).expect("the patrol ended with its link");
        assert_eq!(
            doing(&regiment, Some(&on)),
            SquadDoing::Beat(BeatKind::Patrol)
        );
    }

    fn goal_of(world: &mut World, squad: u8) -> Option<Vec2> {
        let mut banners = world.query::<&Banner>();
        let found = banners
            .iter(world)
            .find(|one| one.leads(0, squad).is_some());
        found.map(|one| one.goal)
    }

    /// Walks every banner on by `seconds`, each body kept at its place.
    fn kept_up(world: &mut World, bodies: &[Entity], seconds: f32) {
        for body in bodies {
            let at = post(world, *body);
            world.get_mut::<Position>(*body).unwrap().0 = at;
        }
        walk_banners(world, seconds);
    }

    fn on_a_route() -> (World, Vec<Entity>, Vec<Vec2>) {
        let here = field();
        let mut world = World::new();
        let mut bodies = Vec::new();
        for squad in 0..3 {
            regiment(&mut world, 0, squad, here);
            bodies.push(soldier(&mut world, 0, squad, here));
        }
        let clicked = vec![
            here + Vec2::new(-300.0, -300.0),
            here + Vec2::new(300.0, 300.0),
            here + Vec2::new(300.0, -300.0),
        ];
        let beat = Beat {
            squads: vec![0, 1, 2],
            stops: clicked.clone(),
            kind: BeatKind::Route,
            outposts: Vec::new(),
        };
        drew(&mut world, beat.clone(), 1);
        assert_eq!(
            goal_of(&mut world, 0),
            None,
            "the other side's route moved ours"
        );
        drew(&mut world, beat, 0);
        let stops: Vec<Vec2> = beat::heard(BeatKind::Route, &clicked)
            .unwrap()
            .into_iter()
            .map(array::open_near)
            .collect();
        (world, bodies, stops)
    }

    fn starts_near(world: &mut World, want: &[(u8, Vec2)]) {
        let tile = rareicon_world::TILE_SIZE as f32;
        for (squad, at) in want {
            let goal = goal_of(world, *squad).expect("a squad never set off");
            assert!(
                goal.distance(field() + *at) <= tile,
                "squad {squad} set off for {}, not {at}",
                goal - field()
            );
        }
    }

    /// The route is the triangle (-300,-300), (300,-300), (300,300), a lap of
    /// 1200 + 600√2: thirds of it fall at its first stop, 82.8 up its second
    /// leg and 165.7 down its third.
    #[test]
    fn squads_on_a_route_set_off_a_third_of_a_lap_apart() {
        let (mut world, ..) = on_a_route();
        starts_near(
            &mut world,
            &[
                (0, Vec2::new(-300.0, -300.0)),
                (1, Vec2::new(300.0, -217.2)),
                (2, Vec2::new(182.8, 182.8)),
            ],
        );
    }

    #[test]
    fn a_squad_only_the_other_side_has_takes_no_share_of_a_route() {
        let here = field();
        let mut world = World::new();
        for squad in 0..2 {
            regiment(&mut world, 0, squad, here);
            soldier(&mut world, 0, squad, here);
        }
        regiment(&mut world, 1, 2, here + Vec2::X * 2000.0);
        let beat = Beat {
            squads: vec![0, 1, 2],
            stops: vec![
                here + Vec2::new(-300.0, -300.0),
                here + Vec2::new(300.0, 300.0),
                here + Vec2::new(300.0, -300.0),
            ],
            kind: BeatKind::Route,
            outposts: Vec::new(),
        };
        drew(&mut world, beat, 0);
        starts_near(
            &mut world,
            &[(0, Vec2::new(-300.0, -300.0)), (1, Vec2::new(300.0, 124.3))],
        );
    }

    #[test]
    fn squads_on_a_route_set_off_spread_round_it_and_hold_at_each_stop() {
        let (mut world, bodies, stops) = on_a_route();
        let starts = beat::spaced(&stops, 3);
        for squad in 0..3 {
            let start = array::open_near(starts[usize::from(squad)].0);
            assert_eq!(goal_of(&mut world, squad), Some(start), "squad {squad}");
        }
        let next = stops[starts[0].1];
        for _ in 0..400 {
            if goal_of(&mut world, 0) == Some(next) {
                break;
            }
            kept_up(&mut world, &bodies, 0.25);
        }
        assert_eq!(goal_of(&mut world, 0), Some(next));
        let after = stops[(starts[0].1 + 1) % stops.len()];
        let mut held = 0.0;
        for _ in 0..400 {
            if goal_of(&mut world, 0) == Some(after) {
                break;
            }
            let on = banner_of(&mut world, 0);
            if on.at == on.goal {
                held += 0.25;
            }
            kept_up(&mut world, &bodies, 0.25);
        }
        assert_eq!(goal_of(&mut world, 0), Some(after), "it never went on");
        assert!(
            held >= beat::beating().stays,
            "it held {held}s at a stop, not {}",
            beat::beating().stays
        );
    }

    fn banner_of(world: &mut World, squad: u8) -> Banner {
        let mut banners = world.query::<&Banner>();
        let found = banners
            .iter(world)
            .find(|one| one.leads(0, squad).is_some());
        found.cloned().expect("it left its route")
    }

    #[test]
    fn a_squad_on_a_route_held_up_by_a_fight_arrives_late_and_skips_no_stop() {
        let (mut world, bodies, stops) = on_a_route();
        let halt = |world: &mut World, halted: bool| {
            let mut banners = world.query::<&mut Banner>();
            for mut one in banners.iter_mut(world) {
                if one.leads(0, 0).is_some() {
                    one.halted = halted;
                }
            }
        };
        let first = goal_of(&mut world, 0).unwrap();
        let at = banner_of(&mut world, 0).at;
        halt(&mut world, true);
        for _ in 0..240 {
            kept_up(&mut world, &bodies, 0.25);
        }
        let held = banner_of(&mut world, 0);
        assert_eq!(
            (held.goal, held.at),
            (first, at),
            "a fight did not hold it up"
        );
        halt(&mut world, false);
        let start = beat::spaced(&stops, 3)[0].1;
        let mut went = Vec::new();
        for _ in 0..2000 {
            let goal = goal_of(&mut world, 0).unwrap();
            if went.last() != Some(&goal) {
                went.push(goal);
            }
            if went.len() == stops.len() + 2 {
                break;
            }
            kept_up(&mut world, &bodies, 0.25);
        }
        let want: Vec<Vec2> = std::iter::once(first)
            .chain((0..=stops.len()).map(|nth| stops[(start + nth) % stops.len()]))
            .collect();
        assert_eq!(went, want, "it skipped a stop or went back");
    }

    #[test]
    fn a_squad_on_a_route_stops_for_a_foe_and_goes_on_round_once_it_is_gone() {
        let (mut world, bodies, stops) = on_a_route();
        let first = goal_of(&mut world, 0).unwrap();
        let at = banner_of(&mut world, 0).at;
        let near = field() + Vec2::X * (array::sighting().reach - 60.0);
        regiment(&mut world, 1, 2, near);
        let foe = soldier(&mut world, 1, 2, near);
        world.run_system_once(super::super::meet).unwrap();
        assert!(
            banner_of(&mut world, 0).halted,
            "a foe in sight let it walk"
        );
        for _ in 0..40 {
            walk_banners(&mut world, 0.25);
        }
        let held = banner_of(&mut world, 0);
        assert_eq!(
            (held.goal, held.at),
            (first, at),
            "it walked through the fight"
        );

        world.despawn(foe);
        world.run_system_once(super::super::meet).unwrap();
        let on = banner_of(&mut world, 0);
        assert!(!on.halted, "it never went on");
        assert_eq!(on.round.as_ref().map(Round::kind), Some(BeatKind::Route));
        let start = beat::spaced(&stops, 3)[0].1;
        let mut went = Vec::new();
        for _ in 0..2000 {
            let goal = goal_of(&mut world, 0).unwrap();
            if went.last() != Some(&goal) {
                went.push(goal);
            }
            if went.len() == stops.len() + 2 {
                break;
            }
            kept_up(&mut world, &bodies, 0.25);
        }
        let want: Vec<Vec2> = std::iter::once(first)
            .chain((0..=stops.len()).map(|nth| stops[(start + nth) % stops.len()]))
            .collect();
        assert_eq!(went, want, "it lost its place on the route");
    }

    #[test]
    fn a_squad_wiped_out_on_a_route_takes_its_banner_down_and_one_down_keeps_it() {
        let (mut world, bodies, _) = on_a_route();
        world
            .entity_mut(bodies[0])
            .insert(crate::session::Fallen::now());
        world.despawn(bodies[1]);
        world
            .entity_mut(bodies[2])
            .insert(mmorpg_net::dim2::Downed::at(
                rareicon_world::WorldTime::default(),
            ));
        kept_up(&mut world, &bodies[2..], 0.25);
        world.flush();
        assert_eq!(
            goal_of(&mut world, 0),
            None,
            "a fallen squad kept its route"
        );
        assert_eq!(goal_of(&mut world, 1), None, "a gone squad kept its route");
        assert!(
            goal_of(&mut world, 2).is_some(),
            "a squad only down lost its route"
        );
    }

    #[test]
    fn a_squad_wiped_out_on_a_patrol_takes_its_banner_down() {
        let here = field();
        let mut world = World::new();
        regiment(&mut world, 0, 1, here);
        let body = soldier(&mut world, 0, 1, here);
        let beat = Beat {
            squads: vec![1],
            stops: square(here),
            kind: BeatKind::Patrol,
            outposts: Vec::new(),
        };
        drew(&mut world, beat, 0);
        world.entity_mut(body).insert(crate::session::Fallen::now());
        walk_banners(&mut world, 0.25);
        world.flush();
        assert_eq!(banner(&mut world), None, "a fallen squad kept its patrol");
    }

    /// A war's outposts stood up round the field, and squad 0 of side 0 at its
    /// middle.
    fn outposts_up() -> (World, Entity) {
        let here = field();
        let mut world = World::new();
        world
            .run_system_once(|mut commands: Commands| {
                super::super::outposts::raise(&mut commands, field());
            })
            .unwrap();
        world.flush();
        regiment(&mut world, 0, 0, here);
        let body = soldier(&mut world, 0, 0, here);
        (world, body)
    }

    /// Squad 0 of side 0 on a route through side 0's first three outposts and
    /// `points`.
    fn on_outposts(points: &[Vec2]) -> (World, Entity) {
        let (mut world, body) = outposts_up();
        let beat = Beat {
            squads: vec![0],
            stops: points.to_vec(),
            kind: BeatKind::Route,
            outposts: vec![0, 1, 2],
        };
        drew(&mut world, beat, 0);
        (world, body)
    }

    fn outpost(world: &mut World, nth: u8) -> Outpost {
        let mut outposts = world.query::<&Outpost>();
        *outposts
            .iter(world)
            .find(|one| one.nth == nth)
            .expect("no such outpost")
    }

    fn falls_to(world: &mut World, nth: u8, side: u8) {
        let mut outposts = world.query::<&mut Outpost>();
        for mut one in outposts.iter_mut(world) {
            if one.nth == nth {
                one.side = side;
            }
        }
    }

    /// Walks squad 0 on for `steps` quarter seconds, its body kept at its
    /// place: each goal it set off for in turn, and what its commander was
    /// told.
    fn walked(world: &mut World, body: Entity, steps: usize) -> (Vec<Vec2>, Vec<(u8, StopLost)>) {
        let (mut went, mut told) = (Vec::new(), Vec::new());
        for _ in 0..steps {
            let goal = goal_of(world, 0).expect("it left its route");
            if went.last() != Some(&goal) {
                went.push(goal);
            }
            let at = post(world, body);
            world.get_mut::<Position>(body).unwrap().0 = at;
            told.extend(walk_banners(world, 0.25));
        }
        (went, told)
    }

    #[test]
    fn a_route_through_its_own_outposts_sets_off_and_one_through_another_s_is_refused() {
        let here = field();
        let (mut world, _) = on_outposts(&[]);
        let stops = banner_of(&mut world, 0).round.expect("no route").stops;
        for nth in 0..3 {
            let at = array::open_near(outpost(&mut world, nth).at);
            assert!(stops.contains(&at), "outpost {nth} is no stop of {stops:?}");
        }

        let theirs = beat::outposting().count;
        for (kind, named) in [
            (BeatKind::Route, vec![0, 1, theirs]),
            (BeatKind::Route, vec![0, 1, 200]),
            (BeatKind::Patrol, vec![0, 1, 2]),
        ] {
            let (mut world, _) = outposts_up();
            let beat = Beat {
                squads: vec![0],
                stops: vec![here + Vec2::new(-100.0, 0.0)],
                kind,
                outposts: named.clone(),
            };
            drew(&mut world, beat, 0);
            assert_eq!(
                banner(&mut world),
                None,
                "a {kind:?} naming outposts {named:?} set off"
            );
        }
    }

    #[test]
    fn a_route_goes_past_an_outpost_its_side_lost_and_its_commander_is_told_once() {
        let point = field() + Vec2::new(-100.0, 0.0);
        let (mut world, body) = on_outposts(&[point]);
        let lost = array::open_near(outpost(&mut world, 1).at);
        let (went, _) = walked(&mut world, body, 4);
        falls_to(&mut world, 1, 1);
        let (later, told) = walked(&mut world, body, 2400);
        assert!(later.len() >= 7, "it went round {} stops", later.len());
        assert!(
            !later[1..].contains(&lost),
            "it went to a lost outpost: {went:?} then {later:?}"
        );
        assert_eq!(
            told,
            vec![(
                0,
                StopLost {
                    squad: 0,
                    outpost: 1
                }
            )],
            "its commander was not told once"
        );
    }

    #[test]
    fn a_route_left_with_two_stops_its_side_holds_holds_and_goes_on_once_one_is_taken_back() {
        let (mut world, body) = on_outposts(&[]);
        falls_to(&mut world, 1, 1);
        let (_, told) = walked(&mut world, body, 600);
        assert!(!told.is_empty(), "its commander was not told");
        let held = banner_of(&mut world, 0);
        assert_eq!(held.at, held.goal, "it is not standing at a stop");
        let (went, _) = walked(&mut world, body, 400);
        assert_eq!(went, vec![held.goal], "it walked on with two stops held");

        falls_to(&mut world, 1, 0);
        let (went, _) = walked(&mut world, body, 400);
        assert!(
            went.len() > 2,
            "it never went on once its outpost was back: {went:?}"
        );
    }

    /// No spacing is kept between squads on a route: one held up gets to its
    /// stops late, and the rest do not wait for it.
    #[test]
    fn a_squad_held_up_on_a_route_holds_none_of_the_others_back() {
        let (mut world, bodies, _) = on_a_route();
        let mut banners = world.query::<&mut Banner>();
        for mut one in banners.iter_mut(&mut world) {
            if one.leads(0, 0).is_some() {
                one.halted = true;
            }
        }
        let first = goal_of(&mut world, 0);
        let mut went: [Vec<Vec2>; 3] = Default::default();
        for _ in 0..1200 {
            for (squad, seen) in went.iter_mut().enumerate() {
                let goal = goal_of(&mut world, squad as u8).unwrap();
                if seen.last() != Some(&goal) {
                    seen.push(goal);
                }
            }
            kept_up(&mut world, &bodies, 0.25);
        }
        assert_eq!(went[0], vec![first.unwrap()], "the held squad went on");
        for (squad, seen) in went.iter().enumerate().skip(1) {
            assert!(
                seen.len() >= 4,
                "squad {squad} waited on the held one: {seen:?}"
            );
        }
    }
}
