//! Each town's squads, walking their beat.
//!
//! Who is in a squad and where the hour has it is `rareicon_world::squad`;
//! this puts a body under each scout, ties the bodies to one squad entity, so
//! orders, ranks and losses are queries over a squad rather than over every
//! scout in the world, and walks each scout to its place in its squad's file.
//!
//! A scout that sees a hostile creature near it leaves the file to fight it,
//! by the blows a companion trades, and goes back to its beat once the
//! creature is dead or the chase has taken it too far. One hurt past half
//! stops to heal itself on its own mana -- see `spells::HealsSelf`.

use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Beast, Downed, Position, Surfaced, Velocity, Wearing, open_to_blows};
use mmorpg_net::{Health, Mana, NpcId, Outfit, PlayerId, PlayerName};
use rareicon_world::items::{Wardrobe, kit_companion};
use rareicon_world::settlement::RowId;
use rareicon_world::squad::{SCOUTS, Scout, squads};

use crate::conduct::{Acts, Conduct, Style, Ward};
use crate::pack::Carrying;
use crate::route::Headway;
use crate::session::{Fallen, Home};
use crate::sight::{Parish, Standing, cell_of};
use crate::spells::{Gathering, HealsSelf};
use crate::vitals::{Mending, rage_of, whole};

/// One of a town's squads, whose scouts are its [`Members`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Squad {
    /// The town it is raised in and keeps watch over.
    pub town: RowId,
    /// Which of the town's squads, from nought.
    pub nth: u8,
}

/// A scout's squad, by the squad's entity.
#[derive(Component, Debug, PartialEq, Eq)]
#[relationship(relationship_target = Members)]
pub struct MemberOf(pub Entity);

/// A squad's scouts, which go when it goes.
#[derive(Component, Debug, Default, PartialEq, Eq)]
#[relationship_target(relationship = MemberOf, linked_spawn)]
pub struct Members(Vec<Entity>);

/// Which scout of its squad a body is, and where it stands watch.
#[derive(Component, Debug, Clone, PartialEq)]
#[require(crate::navigate::Navigating)]
pub struct Posted(pub Scout);

/// How near a hostile creature has to come for a scout to go for it, in world
/// pixels: eight tiles, a little past a minion's notice.
const NOTICE: f32 = 128.0;

/// How far a chase may take a scout from where its beat has it before it
/// gives the creature up, in world pixels: fifteen tiles.
const LEASH: f32 = 240.0;

/// How far a scout comes to a creature already at somebody in its town, in
/// world pixels: forty tiles, most of a town, so whichever squads are nearest
/// answer and a city's far quarter keeps its watch.
const RESPONDS: f32 = 640.0;

/// How far past its town's edge a scout keeps its watch, and further still a
/// fight it took up there, in world pixels.
const WARD_EDGE: f32 = 64.0;
const SEES_OFF: f32 = 48.0;

/// The ground a scout of `town` keeps watch over: its town, and a little past.
pub(crate) fn ward_of(town: RowId) -> Option<Ward> {
    let row = rareicon_world::settlement::settlements()
        .iter()
        .find(|row| row.id == town)?;
    let tile = rareicon_world::chunk::TILE_SIZE as f32;
    let low = row.origin.as_vec2() * tile;
    let high = (row.origin + row.extent).as_vec2() * tile;
    Some(Ward {
        area: Rect::from_corners(low, high).inflate(WARD_EDGE),
        responds: RESPONDS,
    })
}

/// A scout's conduct: its own notice and leash for what wanders by, and its
/// town's watch for what is already at somebody.
pub(crate) fn watch_of(scout: &Scout) -> Conduct {
    Conduct {
        ward: ward_of(scout.town),
        lets_go: SEES_OFF,
        ..Conduct::fighter(style_of(scout.npc), NOTICE, scout.post.at, LEASH)
    }
}

/// How one of the watch fights, by its row's calling: from afar for one
/// raised to, up close for the rest.
pub(crate) fn style_of(npc: rareicon_world::sheet::NpcId) -> Style {
    use rareicon_world::calling::CallingStyle;
    match npc.calling().map(|calling| calling.style()) {
        Some(CallingStyle::Ranged) => Style::Cast,
        _ => Style::Close,
    }
}

/// A scout's whole mana, off its row's sheet as its health is.
pub(crate) fn mana_of(npc: rareicon_world::sheet::NpcId) -> u16 {
    (npc.sheet().max_mp.max(0) as u32 * rareicon_world::sheet::SCALE) as u16
}

/// Present once the squads are raised.
#[derive(Resource)]
pub(crate) struct Raised;

pub struct SquadPlugin;

impl Plugin for SquadPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            raise.run_if(
                not(resource_exists::<Raised>).and_then(|| rareicon_world::warm::WATCH.done()),
            ),
        )
        .add_systems(
            FixedUpdate,
            patrol
                .after(crate::conduct::decide)
                .before(crate::conduct::act::act)
                .in_set(crate::navigate::NavSet::Decide),
        );
    }
}

/// How many looks a role's bodies are drawn from: every look is a figure the
/// client bakes once and shares, so a town's watch is a few dozen of them
/// rather than one for every scout.
pub(crate) const LOOKS: u32 = 32;

/// A look off its town and place, so a squad is five faces, out of the
/// [`LOOKS`] a scout is drawn from.
pub(crate) fn outfit_of(scout: &Scout) -> u8 {
    let town = (scout.town.0 ^ (scout.town.0 >> 32)) as i32;
    let place = i32::from(scout.squad) * SCOUTS as i32 + i32::from(scout.nth);
    let seed = IVec2::new(town, place + 3301);
    (rareicon_world::noise::hash(seed) % LOOKS) as u8
}

/// Every squad at its posts, the first time anybody is here to see them: a
/// body replicated before the server has a client has nobody to be sent to.
fn raise(
    mut commands: Commands,
    players: Query<(), With<PlayerId>>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    if players.is_empty() {
        return;
    }
    raise_watch(&mut commands, squads(), None, &mut parish, &mut allocator);
    commands.insert_resource(Raised);
}

/// A body under each of `scouts`, and a squad entity over each squad of
/// them; each squad belongs to `settlement`'s people when it has one, and
/// goes when it goes.
pub(crate) fn raise_watch(
    commands: &mut Commands,
    scouts: Vec<Scout>,
    settlement: Option<Entity>,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
) {
    let mut squad: Option<(Squad, Entity)> = None;
    for scout in scouts {
        let raised = Squad {
            town: scout.town,
            nth: scout.squad,
        };
        let led = match squad {
            Some((was, led)) if was == raised => led,
            _ => {
                let mut led = commands.spawn(raised);
                if let Some(settlement) = settlement {
                    led.insert(crate::villagers::LivesIn(settlement));
                }
                let led = led.id();
                squad = Some((raised, led));
                led
            }
        };
        stand_watch(commands, parish, allocator, scout, led);
    }
}

/// One scout of a squad led by `led`, at its post and on its beat.
/// One scout of a squad led by `led`, at its post and on its beat.
pub(crate) fn stand_watch(
    commands: &mut Commands,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
    scout: Scout,
    led: Entity,
) -> Entity {
    let cell = cell_of(scout.post.at);
    let room = parish.room(cell, allocator);
    let rage = rage_of(scout.npc);
    let lungs = crate::lungs::lungs_of(scout.npc);
    let mut body = commands.spawn((
        // The squad it keeps watch with is the band that comes for it.
        (MemberOf(led), crate::band::InBand(led)),
        NpcId(scout.npc.0),
        PlayerName(scout.name.to_string()),
        Outfit(outfit_of(&scout)),
        // A real body, so it can fall; `session::fall` and `rise` take
        // anything with health and a name, and it gets up at its post.
        (
            Health::full(whole(scout.npc)),
            // Where a fallen one's replacement comes out, trained: its
            // hall's door, and where its squad falls back to.
            Home(scout.hall),
            Mana::full(mana_of(scout.npc)),
            Mending::default(),
            HealsSelf,
        ),
        Carrying(kit_companion()),
        Wearing(Wardrobe::of(scout.kit())),
        Position(scout.post.at),
        (Velocity(Vec2::ZERO), scout.post.storey),
        (Headway::default(), crate::walk::Paced::default()),
        Replicate::to_clients(NetworkTarget::All),
        Standing(cell),
        Rooms::single(room),
        InterpolationTarget::to_clients(NetworkTarget::All),
        (watch_of(&scout), Acts, Posted(scout), crate::upkeep::Keeps),
    ));
    if let Some(rage) = rage {
        body.insert(rage);
    }
    if let Some(lungs) = lungs {
        body.insert(lungs);
    }
    body.id()
}

/// A scout on its beat: up, and neither fighting nor gathering a heal.
type OnBeat = (
    Without<Fallen>,
    Without<Downed>,
    Without<crate::dormant::Dormant>,
    Without<crate::bear::Bearing>,
    Without<Gathering>,
    Without<crate::trips::Travelling>,
    Without<mmorpg_net::dim2::Planted>,
);

/// What walking a scout needs of its body.
type Patrolling = (
    Entity,
    &'static Posted,
    &'static Position,
    &'static mut Conduct,
    &'static mut crate::navigate::Navigating,
    Has<crate::war::Outrider>,
);

/// A scout's place behind the waypoint it was last given, and what it was
/// worked out for.
struct Placed {
    waypoint: Option<Vec2>,
    stamp: rareicon_world::estate::Stamp,
    goal: rareicon_world::villagers::Spot,
}

/// Asks for each scout to be walked to its place behind the waypoint its squad
/// has reached. A fallen scout is left where it lies: `session::fall` stops
/// it, and `rise` stands it at its post.
fn patrol(
    asking: crate::navigate::Asking,
    mut placed: Local<EntityHashMap<Placed>>,
    mut scouts: Query<Patrolling, OnBeat>,
) {
    let (now, tick) = (asking.now(), asking.tick());
    let stamp = rareicon_world::estate::stamp();
    // Let go of the gone now and then, rather than kept for every scout that
    // ever stood a beat.
    if tick.is_multiple_of(256) {
        placed.retain(|who, _| scouts.contains(*who));
    }
    for (who, posted, at, mut conduct, mut navigating, outrider) in &mut scouts {
        // A fight is held from where it was taken up: a post walked on with
        // the beat left a foe the leash had let it take beyond it a moment
        // later, and the scout walked on past it.
        if conduct.walks_itself() || conduct.breather > 0.0 {
            continue;
        }
        // Its place behind a waypoint is lines tried against the ground, and
        // it changes only with the waypoint or with what is built: asked
        // afresh every tick for every scout, it was most of what a beat cost.
        let waypoint = posted.0.waypoint(now);
        let goal = match placed.get(&who) {
            Some(was) if was.waypoint == waypoint && was.stamp == stamp => was.goal,
            _ => {
                let goal = posted.0.goal_behind(waypoint);
                placed.insert(
                    who,
                    Placed {
                        waypoint,
                        stamp,
                        goal,
                    },
                );
                goal
            }
        };
        if conduct.post != goal.at {
            conduct.post = goal.at;
        }
        // A soldier faster than its march would stop and start at every tile.
        let walk = crate::war::walk_of(outrider);
        let pace = conduct
            .in_step
            .filter(|_| at.0.distance(goal.at) <= crate::war::in_place())
            .map_or(walk, |pace| pace.min(walk));
        navigating.ask(goal, pace, tick);
    }
}

/// A creature a scout may fight: the realm's enemy, alive, and up where a blow
/// lands.
pub(crate) type Foe = (
    Entity,
    &'static Beast,
    &'static Position,
    &'static Health,
    Has<Surfaced>,
);

pub(crate) fn fair_game(beast: &Beast, health: &Health, surfaced: bool) -> bool {
    !health.is_dead() && beast.npc.is_realms_enemy() && open_to_blows(beast.npc, surfaced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conduct::Goal;
    use crate::hours::Hours;

    /// Spawned at its post at the turn of a leg, a scout walks off toward
    /// its place behind the waypoint its squad has reached.
    #[test]
    fn a_scout_walks_its_beat() {
        let scout = squads()
            .into_iter()
            .find(|scout| scout.town == RowId::of("long-field-village") && scout.nth == 0)
            .expect("long field keeps a squad");
        let now = rareicon_world::WorldTime::from_days(3.5);
        let goal = scout.goal(now).at;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(now))
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, patrol.in_set(crate::navigate::NavSet::Decide));
        let body = app
            .world_mut()
            .spawn((
                Position(scout.post.at),
                Velocity(Vec2::ZERO),
                scout.post.storey,
                Headway::default(),
                Conduct::fighter(Style::Close, NOTICE, scout.post.at, LEASH),
                Posted(scout.clone()),
            ))
            .id();
        let before = scout.post.at.distance(goal);
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        for _ in 0..(3.0 / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
        }
        let after = app.world().get::<Position>(body).unwrap().0.distance(goal);
        assert!(
            after < before,
            "the scout went from {before} to {after} away"
        );
    }

    /// A scout at a fight is left to it: its post stays where the fight was
    /// taken up, however far the beat has gone on, and the beat does not
    /// walk it.
    #[test]
    fn a_fight_holds_the_scouts_post() {
        let scout = squads()
            .into_iter()
            .find(|scout| scout.town == RowId::of("long-field-village") && scout.nth == 0)
            .expect("long field keeps a squad");
        let now = rareicon_world::WorldTime::from_days(3.5);
        let taken_up = scout
            .goal(rareicon_world::WorldTime::from_days(3.5 - 1.0 / 24.0))
            .at;
        assert_ne!(
            taken_up,
            scout.goal(now).at,
            "the beat stood still for an hour"
        );
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(now))
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, patrol.in_set(crate::navigate::NavSet::Decide));
        let foe = app.world_mut().spawn_empty().id();
        let body = app
            .world_mut()
            .spawn((
                Position(taken_up),
                Velocity(Vec2::ZERO),
                scout.post.storey,
                Headway::default(),
                Conduct {
                    goal: Goal::Fight(foe),
                    ..Conduct::fighter(Style::Close, NOTICE, taken_up, LEASH)
                },
                Posted(scout.clone()),
            ))
            .id();
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(0.1));
        app.world_mut().run_schedule(FixedUpdate);
        let world = app.world();
        assert_eq!(world.get::<Conduct>(body).unwrap().post, taken_up);
        assert_eq!(world.get::<Position>(body).unwrap().0, taken_up);
    }

    /// Just out of a fight, a scout stands where it ended for a breath
    /// rather than its post walking on with the beat, so the rest of a pack
    /// is still judged from where it fought.
    #[test]
    fn a_breather_holds_the_scouts_post() {
        let scout = squads()
            .into_iter()
            .find(|scout| scout.town == RowId::of("long-field-village") && scout.nth == 0)
            .expect("long field keeps a squad");
        let now = rareicon_world::WorldTime::from_days(3.5);
        let fought_at = scout
            .goal(rareicon_world::WorldTime::from_days(3.5 - 1.0 / 24.0))
            .at;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(now))
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, patrol.in_set(crate::navigate::NavSet::Decide));
        let body = app
            .world_mut()
            .spawn((
                Position(fought_at),
                Velocity(Vec2::ZERO),
                scout.post.storey,
                Headway::default(),
                Conduct {
                    breather: crate::conduct::BREATHER,
                    ..Conduct::fighter(Style::Close, NOTICE, fought_at, LEASH)
                },
                Posted(scout.clone()),
            ))
            .id();
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(0.1));
        app.world_mut().run_schedule(FixedUpdate);
        let world = app.world();
        assert_eq!(world.get::<Conduct>(body).unwrap().post, fought_at);
        assert_eq!(world.get::<Position>(body).unwrap().0, fought_at);
    }

    fn a_town_on_watch() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Time<Fixed>>()
            .init_resource::<crate::near::Near>()
            .init_resource::<crate::conduct::Menaces>()
            .insert_resource(Hours(rareicon_world::WorldTime::from_days(3.5)))
            .add_systems(
                Update,
                (
                    crate::near::answer,
                    crate::near::gather,
                    crate::conduct::menaces,
                    crate::conduct::decide,
                )
                    .chain(),
            );
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        app
    }

    /// Long enough for an ask to be answered and acted on.
    fn watch(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    fn goal(app: &App, scout: Entity) -> Goal {
        app.world().get::<Conduct>(scout).unwrap().goal
    }

    fn a_scout(app: &mut App, at: Vec2) -> Entity {
        let scout = squads().into_iter().next().expect("some town has a squad");
        let post = scout.goal(rareicon_world::WorldTime::from_days(3.5)).at;
        app.world_mut()
            .spawn((
                Conduct {
                    post,
                    ..watch_of(&scout)
                },
                Posted(scout),
                Position(post + at),
            ))
            .id()
    }

    /// A spot in `scout`'s town `away` from it, toward the town's middle.
    fn in_town(app: &App, scout: Entity, away: f32) -> Vec2 {
        let at = app.world().get::<Position>(scout).unwrap().0;
        let ward = app.world().get::<Conduct>(scout).unwrap().ward.unwrap();
        let toward = (ward.area.center() - at).normalize_or(Vec2::X);
        let there = at + toward * away;
        assert!(ward.area.contains(there), "the town is smaller than {away}");
        there
    }

    /// A goblin set on somebody of the realm, as its own conduct has it.
    fn a_goblin_at(app: &mut App, at: Vec2, victim: Entity) -> Entity {
        let goblin = a_goblin(app, at);
        app.world_mut().entity_mut(goblin).insert(Conduct {
            goal: Goal::Fight(victim),
            side: crate::conduct::Side::Wild,
            ..Conduct::fighter(Style::Close, 0.0, at, 0.0)
        });
        goblin
    }

    /// A squad choosing on one tick between two creatures shares them out
    /// rather than all taking the first: no more than enough at either.
    #[test]
    fn a_squad_shares_out_two_creatures() {
        let mut app = a_town_on_watch();
        let scouts: Vec<Entity> = (0..6).map(|_| a_scout(&mut app, Vec2::ZERO)).collect();
        let there = in_town(&app, scouts[0], NOTICE * 2.0);
        let player = app
            .world_mut()
            .spawn((PlayerId(1), Position(there), Health::full(100)))
            .id();
        let one = a_goblin_at(&mut app, there + Vec2::new(8.0, 0.0), player);
        let other = a_goblin_at(&mut app, there + Vec2::new(-8.0, 0.0), player);
        watch(&mut app);
        let at = |foe: Entity| {
            scouts
                .iter()
                .filter(|scout| goal(&app, **scout) == Goal::Fight(foe))
                .count()
        };
        let mobbed = usize::from(crate::conduct::MOBBED);
        assert!(
            at(one) <= mobbed && at(other) <= mobbed,
            "{} and {}",
            at(one),
            at(other)
        );
        assert_eq!(at(one) + at(other), scouts.len(), "a scout stood by");
    }

    /// A scout answers a creature at somebody anywhere near in its town,
    /// well past what it would notice wandering by.
    #[test]
    fn a_scout_comes_to_whoever_in_its_town_is_set_upon() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let there = in_town(&app, scout, NOTICE * 2.5);
        let player = app
            .world_mut()
            .spawn((PlayerId(1), Position(there), Health::full(100)))
            .id();
        let goblin = a_goblin_at(&mut app, there + Vec2::new(8.0, 0.0), player);
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Fight(goblin), "it let the town be");
    }

    /// Of two creatures at somebody, the nearer one already has as many of
    /// the watch at it as it needs, so a scout coming to the fray takes the
    /// other.
    #[test]
    fn a_scout_answers_the_creature_nobody_is_at() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let near = in_town(&app, scout, NOTICE * 1.5);
        let far = in_town(&app, scout, NOTICE * 2.5);
        let mut set_upon = |at: Vec2, n: u64| {
            let player = app
                .world_mut()
                .spawn((PlayerId(n), Position(at), Health::full(100)))
                .id();
            a_goblin_at(&mut app, at + Vec2::new(8.0, 0.0), player)
        };
        let mobbed = set_upon(near, 1);
        let alone = set_upon(far, 2);
        for _ in 0..crate::conduct::MOBBED {
            app.world_mut().spawn((
                // Fighting it and keeping to it, as the watch at it would: a
                // body that could not would let it go the moment it chose.
                Conduct {
                    goal: Goal::Fight(mobbed),
                    ..Conduct::fighter(Style::Close, NOTICE, near, LEASH)
                },
                Position(near),
            ));
        }
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Fight(alone), "it joined the crowd");
    }

    /// A player's minions at a creature crowd it as the watch would, so a
    /// scout coming to the fray takes the other.
    #[test]
    fn a_scout_leaves_a_creature_to_the_minions_at_it() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let near = in_town(&app, scout, NOTICE * 1.5);
        let far = in_town(&app, scout, NOTICE * 2.5);
        let mut set_upon = |at: Vec2, n: u64| {
            let player = app
                .world_mut()
                .spawn((PlayerId(n), Position(at), Health::full(100)))
                .id();
            a_goblin_at(&mut app, at + Vec2::new(8.0, 0.0), player)
        };
        let mobbed = set_upon(near, 1);
        let alone = set_upon(far, 2);
        for _ in 0..crate::conduct::MOBBED {
            app.world_mut()
                .spawn((crate::minions::Shoving::at(mobbed), Position(near)));
        }
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Fight(alone), "it joined the crowd");
    }

    /// A goblin one of the watch is fighting brings the town's magi to it
    /// from well past their notice; another scout leaves it to the one at it.
    #[test]
    fn a_mage_comes_to_what_the_watch_is_fighting() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let mage = a_scout(&mut app, Vec2::new(4.0, 0.0));
        app.world_mut().get_mut::<Conduct>(mage).unwrap().style = Style::Cast;
        let there = in_town(&app, scout, NOTICE * 2.5);
        let goblin = a_goblin(&mut app, there);
        app.world_mut().spawn((
            Conduct {
                goal: Goal::Fight(goblin),
                ..Conduct::fighter(Style::Close, 0.0, there, 0.0)
            },
            Position(there + Vec2::new(10.0, 0.0)),
        ));
        watch(&mut app);
        assert_eq!(goal(&app, mage), Goal::Fight(goblin), "the mage held back");
        assert_eq!(
            goal(&app, scout),
            Goal::Idle,
            "the scout joined a fight it was not asked to"
        );
    }

    /// The same creature not at anybody is left to wander by.
    #[test]
    fn a_scout_lets_a_creature_at_nobody_be() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let there = in_town(&app, scout, NOTICE * 2.5);
        a_goblin(&mut app, there);
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Idle);
    }

    /// The same creature, once a villager has cried out at it, is come to.
    #[test]
    fn a_scout_comes_to_a_creature_the_alarm_is_raised_over() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let there = in_town(&app, scout, NOTICE * 2.5);
        let goblin = a_goblin(&mut app, there);
        app.insert_resource(crate::villagers::Alarms(vec![(goblin, there)]));
        watch(&mut app);
        assert_eq!(
            goal(&app, scout),
            Goal::Fight(goblin),
            "the cry went unheeded"
        );
    }

    fn a_goblin(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Beast {
                    npc: rareicon_world::sheet::NpcId::of("goblin"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(at),
                Health::full(100),
            ))
            .id()
    }

    #[test]
    fn a_scout_goes_for_a_hostile_creature_it_sees() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let at = app.world().get::<Position>(scout).unwrap().0;
        let near = a_goblin(&mut app, at + Vec2::new(NOTICE * 0.5, 0.0));
        a_goblin(&mut app, at + Vec2::new(NOTICE * 2.0, 0.0));
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Fight(near), "it let the goblin be");
    }

    #[test]
    fn a_scout_lets_a_far_creature_be() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let at = app.world().get::<Position>(scout).unwrap().0;
        a_goblin(&mut app, at + Vec2::new(NOTICE * 1.5, 0.0));
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Idle);
    }

    #[test]
    fn a_scout_goes_back_to_its_beat_once_its_creature_is_dead() {
        let mut app = a_town_on_watch();
        let scout = a_scout(&mut app, Vec2::ZERO);
        let at = app.world().get::<Position>(scout).unwrap().0;
        let goblin = a_goblin(&mut app, at + Vec2::new(20.0, 0.0));
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Fight(goblin));
        app.world_mut().get_mut::<Health>(goblin).unwrap().current = 0;
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Idle);
    }

    #[test]
    fn a_chase_too_far_from_the_beat_is_given_up() {
        let mut app = a_town_on_watch();
        // Past its leash, and out of its town's ward, where a scout keeps any
        // fight it took up.
        let first = squads().into_iter().next().expect("some town has a squad");
        let post = first.goal(rareicon_world::WorldTime::from_days(3.5)).at;
        let ward = ward_of(first.town)
            .expect("its town")
            .area
            .inflate(SEES_OFF);
        let away = [1.5, 2.0, 2.5, 3.0]
            .into_iter()
            .flat_map(|leashes| {
                [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y].map(|way| way * LEASH * leashes)
            })
            .find(|off| {
                [*off, *off + Vec2::new(20.0, 0.0)]
                    .iter()
                    .all(|by| !ward.contains(post + *by))
            })
            .expect("a beat a chase can leave its town from");
        let scout = a_scout(&mut app, away);
        let at = app.world().get::<Position>(scout).unwrap().0;
        let goblin = a_goblin(&mut app, at + Vec2::new(20.0, 0.0));
        app.world_mut().get_mut::<Conduct>(scout).unwrap().goal = Goal::Fight(goblin);
        watch(&mut app);
        assert_eq!(goal(&app, scout), Goal::Idle, "it chased on past its leash");
    }

    /// Every scout in the realm wears one of a few dozen looks, so the
    /// client bakes a handful of figures rather than one for each.
    #[test]
    fn the_watch_is_a_few_dozen_looks() {
        let looks: std::collections::HashSet<u8> = squads().iter().map(outfit_of).collect();
        assert!(looks.len() as u32 <= LOOKS, "{} looks", looks.len());
        assert!(
            looks.len() > 8,
            "a watch of {} faces is a crowd of twins",
            looks.len()
        );
    }

    #[test]
    fn a_scout_is_as_hardy_as_its_row_says() {
        let scout = squads().into_iter().next().expect("some town has a squad");
        let row = scout.npc.sheet().max_hp as u32 * rareicon_world::sheet::SCALE;
        assert_eq!(u32::from(whole(scout.npc)), row);
        assert!(row > 0);
    }
}

/// The whole server, as a player meets it: a town raised round a player
/// standing in it, and a slime set down beside one of its scouts.
#[cfg(test)]
mod on_watch {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;
    use lightyear::prelude::RoomPlugin;
    use lightyear::prelude::server::ServerPlugins;
    use mmorpg_net::dim2::{Creature, Driven, PlayerInput};
    use mmorpg_net::{TICK_HZ, dim2};

    use super::*;
    use crate::conduct::Goal;
    use mmorpg_net::dim2::Storey;

    /// The server with a player standing at the first town's first post,
    /// which raises the town round it.
    fn served() -> (App, Vec2) {
        let tick = Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
            .add_plugins(bevy::state::app::StatesPlugin)
            .add_plugins(ServerPlugins {
                tick_duration: tick,
            })
            .add_plugins(RoomPlugin)
            .add_plugins(dim2::ProtocolPlugin)
            .add_plugins(crate::RareiconServer);
        app.finish();
        app.cleanup();

        let post = squads()
            .into_iter()
            .next()
            .expect("a town keeps a squad")
            .post
            .at;
        app.world_mut().spawn((
            PlayerId(9_000),
            PlayerName("watcher".into()),
            Outfit(0),
            Health::full(1000),
            Position(post),
            (Velocity(Vec2::ZERO), Storey::GROUND),
            lightyear::input::native::prelude::ActionState::<PlayerInput>::default(),
            Driven,
        ));
        (app, post)
    }

    #[test]
    #[ignore = "raises a whole town, half a minute: cargo test -- --ignored"]
    fn a_scout_fights_the_slime_beside_it() {
        let (mut app, post) = served();
        for _ in 0..60 {
            app.update();
        }
        let (scout, at) = app
            .world_mut()
            .query_filtered::<(Entity, &Position), With<Posted>>()
            .iter(app.world())
            .min_by(|a, b| a.1.0.distance(post).total_cmp(&b.1.0.distance(post)))
            .map(|(scout, at)| (scout, at.0))
            .expect("no scout was raised");
        let slime = app
            .world_mut()
            .spawn((
                Beast::grown(
                    Creature::Slime,
                    0,
                    rareicon_world::chunk::world_to_tile(at),
                    0,
                ),
                Position(at + Vec2::new(12.0, 0.0)),
                Velocity(Vec2::ZERO),
                Health::full(1000),
            ))
            .id();
        let mut seen = Vec::new();
        for n in 0..90 {
            app.update();
            let world = app.world();
            let conduct = world.get::<Conduct>(scout).copied();
            seen.push((
                n,
                conduct.map(|c| c.goal),
                conduct.map(|c| c.post),
                world.get::<Position>(scout).map(|p| p.0.distance(at)),
                world.get::<crate::near::Sought>(scout).copied(),
                world.get::<crate::dormant::Dormant>(scout).is_some(),
                world.get::<Health>(slime).map(|h| h.current),
            ));
        }
        let fought = seen
            .iter()
            .any(|(_, goal, ..)| *goal == Some(Goal::Fight(slime)));
        assert!(fought, "the scout never went for the slime: {seen:#?}");
        // Held from where it was taken up, while the beat walks on: a post
        // walked on with the beat let the fight go and the scout walk past.
        let held: Vec<_> = seen
            .iter()
            .skip_while(|(_, goal, ..)| *goal != Some(Goal::Fight(slime)))
            .collect();
        assert!(
            held.iter()
                .all(|(_, goal, post, ..)| *goal == Some(Goal::Fight(slime)) && *post == held[0].2),
            "the scout let a live slime go, or its post wandered: {held:#?}"
        );
        assert!(
            app.world()
                .get::<Health>(slime)
                .is_none_or(|health| health.current < 1000),
            "the scout went for the slime but never struck it"
        );
    }

    /// A squad come at a slime from one side rings it at striking reach:
    /// none of them stands in the slime, nor two in one another, for longer
    /// than a step round takes. Counted until the slime comes apart.
    #[test]
    #[ignore = "raises a whole town, half a minute: cargo test -- --ignored"]
    fn a_squad_rings_its_slime_clear_of_it_and_each_other() {
        use bevy::ecs::system::RunSystemOnce;
        use rareicon_world::fauna::{SLIME_GIRTH, generation_of, slime_size};
        use rareicon_world::sheet::GUARD_REACH;

        let (mut app, post) = served();
        // Ticks counted, not timed, so the day has the town where it had it
        // the last run; the wait is for the workers laying the world out.
        for _ in 0..300 {
            app.update();
        }
        crate::waits::answered("the country round the post", || {
            let roads = rareicon_world::settle::network::round(post)
                .all(rareicon_world::settle::network::is_built);
            let ground = crate::movement::chunks_round(post).all(rareicon_world::levels_worked);
            (roads && ground).then_some(())
        });
        let tile = rareicon_world::chunk::world_to_tile(post + Vec2::new(0.0, 120.0));
        let middle = (tile.as_vec2() + 0.5) * rareicon_world::TILE_SIZE as f32;
        let rows = squads();
        let ran = app.world_mut().run_system_once(
            move |mut commands: Commands,
                  mut parish: ResMut<Parish>,
                  mut allocator: ResMut<RoomAllocator>| {
                crate::beasts::put_out(
                    &mut commands,
                    &mut parish,
                    &mut allocator,
                    tile,
                    Creature::Slime,
                    1,
                );
                let led = commands
                    .spawn(Squad {
                        town: rows[0].town,
                        nth: 0,
                    })
                    .id();
                for nth in 0..SCOUTS {
                    let mut scout = rows[nth % rows.len()].clone();
                    let off = Vec2::new(50.0 + (nth % 2) as f32 * 14.0, nth as f32 * 10.0 - 25.0);
                    scout.post.at = middle + off;
                    scout.beat = std::sync::Arc::from([scout.post.at]);
                    scout.walks = (0, 1);
                    stand_watch(&mut commands, &mut parish, &mut allocator, scout, led);
                }
            },
        );
        ran.expect("the squad and its slime");
        let feet = crate::crowd::APART / 2.0;
        let mut slime_runs: std::collections::HashMap<Entity, usize> = Default::default();
        let mut pair_runs: std::collections::HashMap<(Entity, Entity), usize> = Default::default();
        let (mut in_slime, mut in_each_other, mut fought) = (0, 0, 0);
        for _ in 0..600 {
            app.update();
            let world = app.world_mut();
            let Some((slime, there, size)) = world
                .query_filtered::<(Entity, &Position, &Beast), Without<crate::beasts::Slain>>()
                .iter(world)
                .find(|(_, at, beast)| at.0.distance(middle) < 120.0 && beast.brood == 0)
                .map(|(slime, at, beast)| (slime, at.0, slime_size(generation_of(beast.brood))))
            else {
                break;
            };
            let ring: Vec<(Entity, Vec2)> = world
                .query_filtered::<(Entity, &Position, &Conduct), With<Posted>>()
                .iter(world)
                .filter(|(_, at, conduct)| {
                    conduct.goal == Goal::Fight(slime) && at.0.distance(there) < GUARD_REACH * 1.4
                })
                .map(|(scout, at, _)| (scout, at.0))
                .collect();
            fought += usize::from(!ring.is_empty());
            for (scout, at) in &ring {
                let into = SLIME_GIRTH * size + feet - at.distance(there);
                let run = slime_runs.entry(*scout).or_default();
                *run = if into > 1.0 { *run + 1 } else { 0 };
                in_slime = in_slime.max(*run);
            }
            for (nth, (one, at)) in ring.iter().enumerate() {
                for (other, there) in &ring[nth + 1..] {
                    let run = pair_runs.entry((*one, *other)).or_default();
                    *run = if at.distance(*there) < crate::crowd::APART * 0.8 {
                        *run + 1
                    } else {
                        0
                    };
                    in_each_other = in_each_other.max(*run);
                }
            }
        }
        assert!(
            fought > 30,
            "the squad hardly fought the slime: {fought} ticks"
        );
        assert!(
            in_slime <= 6,
            "a scout stood in the slime {in_slime} ticks running"
        );
        assert!(
            in_each_other <= 14,
            "two scouts stood in each other {in_each_other} ticks running"
        );
    }
}
