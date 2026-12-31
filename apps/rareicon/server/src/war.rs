//! War Sim's battle: two armies on open ground, each a side a link commands or,
//! with nobody to, the marshal runs. A side has three generals on the field who
//! each lead a share of its squads: a commander's own body and party, or
//! stand-ins for a side nobody leads. A squad whose general is down fights on
//! and takes no new orders. The soldiers are the watch's bodies and conduct, and
//! a march is a squad's beat moved. See `docs/plans/rareicon-war-sim`.

use std::cell::LazyCell;
use std::sync::Arc;
use std::time::Duration;

use bevy::ecs::entity::EntityHashMap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Companion, Downed, GeneralRoll, March, OutpostRoll, Position, RoadStop, Soldier, SquadDoing,
    SquadRoll, SquadStance, StopLost, WarOrder, WarRoll, WarTally, WarWord,
};
use mmorpg_net::{GameChannel, Health, PlayerId, PlayerName};
use rareicon_world::array::{self, SIDES};

use crate::conduct::{Acts, Can, Conduct, Goal, Style};
use crate::route::Headway;
use crate::session::{Fallen, Home};
use crate::sight::{Parish, SeenBy, SideRooms};
use crate::spells::HealsSelf;
use crate::squads::{MemberOf, Posted, Squad, stand_watch, watch_of};
use crate::view::held;
use rareicon_world::squad::{SCOUTS, Scout};

mod beats;
mod borders;
mod outposts;
mod outriders;
pub(crate) use outriders::{Outrider, walk_of};

/// This server stages a war.
#[derive(Resource, Clone, Copy, Debug)]
pub struct WarMatch;

/// Stages a war on `app`, under `sky` and, when asked, with the clock stood at
/// `clock` of the first day. Both are the server's resources rather than the
/// muster's, so they hold from the first tick to the last and go to each link
/// with the hour.
pub fn stage(app: &mut App, sky: rareicon_world::weather::Sky, clock: Option<f32>) {
    app.insert_resource(WarMatch)
        .insert_resource(crate::ArriveAt(field()))
        .insert_resource(mmorpg_net::dim2::Sky(sky));
    if let Some(clock) = clock {
        let day = rareicon_world::WorldTime::default().day();
        app.insert_resource(mmorpg_net::dim2::HeldHour(
            rareicon_world::WorldTime::on_day(day, clock),
        ));
    }
}

/// The side a link leads, while its player is on it.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Commander {
    pub(crate) side: u8,
}

/// The side each player was given, by who they are and not by their link:
/// one who drops and comes back finds it waiting, and a watcher on the next
/// link is not handed it meanwhile.
#[derive(Resource, Default, Debug)]
pub(crate) struct Held(HashMap<u64, u8>);

#[derive(Resource)]
struct Mustered;

/// A war under way with no muster, for a bench that stands its own armies up.
#[cfg(feature = "bench")]
pub fn under_way(world: &mut World) {
    world.insert_resource(Mustered);
}

/// `order` given by `side`'s commander, for a bench with no link to give it.
#[cfg(feature = "bench")]
pub fn give(world: &mut World, side: u8, order: March) {
    use bevy::ecs::system::RunSystemOnce;
    let Some(order) = heard(order, field()) else {
        return;
    };
    let ran = world.run_system_once(
        move |mut soldiers: Query<Ranks>,
              mut regiments: Query<Commanded>,
              mut banners: Query<(Entity, &mut Banner)>,
              mut commands: Commands| {
            obey(
                &order,
                Some(&Commander { side }),
                &mut soldiers,
                &mut regiments,
                &mut banners,
                &mut commands,
                None,
            );
        },
    );
    if let Err(why) = ran {
        warn!("give: {why}");
    }
}

/// A soldier's place in its squad, for [`array::place`].
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Rank(pub(crate) u8);

/// One of a side's generals, on their body, which falls as any body does. A
/// side always has its [`array::generals`]: stand-ins until a commander's bodies take
/// their places.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct General {
    pub side: u8,
    pub nth: u8,
}

/// What a squad was last told, which holds until it is told something else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Word {
    /// Keep to where it was sent, by its stance.
    #[default]
    Stand,
    /// Keep to where it was sent, whatever comes near.
    Hold,
    /// Go at this one of the enemy's, by its number.
    Attack(u8),
    /// Keep by this general of its own side.
    Guard(u8),
}

/// What stands over one of a war's squads, on the squad's entity.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Regiment {
    pub side: u8,
    pub squad: u8,
    /// The general it takes its orders from.
    pub general: u8,
    pub word: Word,
    pub stance: SquadStance,
    /// Where its point was sent, which a fight is measured from and a squad
    /// that comes back comes back to.
    pub anchor: Vec2,
    /// Where its point is going now, and the way it faces there.
    pub point: Vec2,
    pub facing: Vec2,
    /// Which of the enemy's it is going at, by its number.
    pub aim: Option<u8>,
    /// Bodies on their feet, at the last look.
    pub standing: u8,
    /// Which [`Rank`]s were on their feet when its places were last dealt, a
    /// bit each.
    ranks: u8,
}

impl Regiment {
    pub fn raised(side: u8, squad: u8, anchor: Vec2, facing: Vec2) -> Self {
        Regiment {
            side,
            squad,
            general: array::general_of(squad),
            word: Word::Stand,
            stance: SquadStance::default(),
            anchor,
            point: anchor,
            facing,
            aim: None,
            standing: rareicon_world::squad::SCOUTS as u8,
            ranks: 0,
        }
    }
}

/// On a squad's entity while its general is down: it fights on as it was and
/// hears no order. The one place a system looks to see a squad has nobody over
/// it; see `docs/plans/rareicon-war-orders`.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Leaderless;

/// One march under way, on an entity of its own: the squads it moves and a
/// point that walks for them, so an army goes as one shape and not each body
/// its own way. Gone once it arrives, or once its last squad is told
/// something else.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Banner {
    side: u8,
    /// Squads, by number, with the place across the shape each was dealt.
    squads: Vec<(u8, usize)>,
    /// How many places the shape has.
    count: usize,
    shape: array::Shape,
    /// The shape it walks in now: its own, or a column through a gap.
    walks: array::Shape,
    /// Where its point is.
    at: Vec2,
    goal: Vec2,
    /// The way it walks.
    facing: Vec2,
    /// The way it was told to face at its goal, if any.
    turns_to: Option<Vec2>,
    /// The marches after this one, in turn.
    then: Vec<Leg>,
    /// Where its point was when its squads were last sent on.
    sent_from: Vec2,
    /// Seconds it has waited on its bodies.
    waited: f32,
    /// Whether it stops for what it meets on the way, and whether it has.
    engages: bool,
    halted: bool,
    /// Which of the enemy's its squads are at now, by number: its point waits
    /// where it is until that one is gone.
    foe: Option<u8>,
    /// The line it walks round once its marches run out, if it is on one.
    round: Option<beats::Round>,
    /// Where a march of outriders alone rides back to, once it sees the enemy
    /// or reaches the last of its marches.
    home: Option<Vec2>,
}

/// A march a banner holds after the one it is on, or an attack on `foe`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Leg {
    goal: Vec2,
    shape: array::Shape,
    turns_to: Option<Vec2>,
    engages: bool,
    foe: Option<u8>,
}

impl Banner {
    /// The way it faces once at its goal.
    fn ends_facing(&self) -> Vec2 {
        self.turns_to.unwrap_or(self.facing)
    }

    fn leads(&self, side: u8, squad: u8) -> Option<usize> {
        (self.side == side)
            .then(|| self.squads.iter().find(|(one, _)| *one == squad))
            .flatten()
            .map(|(_, place)| *place)
    }

    /// Where `squad` of `side` ends this march and each one held after it, if
    /// it is under this banner. Its place is dealt afresh at each turn, which
    /// the roll after it tells.
    fn road(&self, side: u8, squad: u8) -> Option<Vec<RoadStop>> {
        let place = self.leads(side, squad)?;
        let (mut from, mut ends) = (self.goal, self.ends_facing());
        let first = array::point(self.shape, from, ends, place, self.count);
        let mut road = vec![self.foe.map_or(RoadStop::At(first), RoadStop::Foe)];
        let count = self.squads.len();
        for leg in &self.then {
            if let Some(foe) = leg.foe {
                road.push(RoadStop::Foe(foe));
                continue;
            }
            let facing = array::facing(from, leg.goal, ends);
            ends = leg.turns_to.unwrap_or(facing);
            let end = array::point(leg.shape, leg.goal, ends, place, count);
            road.push(RoadStop::At(end));
            from = leg.goal;
        }
        Some(road)
    }

    /// World pixels a second its point walks.
    fn pace(&self) -> f32 {
        let squads = self.squads.iter().map(|(squad, _)| *squad);
        array::marching().pace * outriders::march_pace(squads)
    }

    /// Where its squads are sent now: a little ahead of its point, so a body
    /// keeping up walks on and does not stop at every step.
    fn lead(&self, near: f32) -> Vec2 {
        self.at.move_towards(self.goal, near)
    }

    /// Where the soldier of each rank of the squad in `place` stands round
    /// `at`, worked out once, when the first is asked for.
    fn slots(&self, at: Vec2, place: usize) -> impl Fn(usize) -> Vec2 {
        let places =
            LazyCell::new(move || array::places(self.walks, at, self.facing, place, self.count));
        move |rank| array::of_rank(&places, rank)
    }

    /// Deals its squads their places in `walks` again by where they stand, so
    /// none cross as it changes shape, and tells each where it now ends.
    fn deal(&mut self, walks: array::Shape, regiments: &mut Query<Commanded>) {
        let points: Vec<Vec2> = self
            .squads
            .iter()
            .map(|(squad, _)| {
                regiments
                    .iter()
                    .find(|(one, _)| one.side == self.side && one.squad == *squad)
                    .map_or(self.at, |(one, _)| one.point)
            })
            .collect();
        let places = array::dealt(walks, &points, self.facing);
        let ends = self.ends_facing();
        let (shape, goal, count, side) = (self.shape, self.goal, self.count, self.side);
        for ((squad, place), dealt) in self.squads.iter_mut().zip(places) {
            *place = dealt;
            let anchor = array::point(shape, goal, ends, dealt, count);
            sent(regiments, side, *squad, anchor, ends);
        }
        self.walks = walks;
    }
}

/// What the watch has and a war's bodies do not. A heal drops its fight: two
/// lines stood healing faster than they struck, and nobody fell in five minutes.
/// A `Home` is where a losing squad runs to: half of every army walked off to
/// its muster spot and back, and a war with no `Home` falls back to its place in
/// the line. Which of those a soldier does belongs to morale, when it comes.
pub(crate) type ForTheWatch = (HealsSelf, Home);

/// World pixels from the field's middle to each side's line.
const FRONT: f32 = 192.0;

/// World pixels behind its place in the line a soldier runs for once its squad
/// breaks: off the field, toward its own side's end of it.
const ROUTS_TO: f32 = 480.0;

const TALLY_EVERY: Duration = Duration::from_secs(1);

/// How often the marshal looks over the field and sends its squads again.
const MARSHAL_EVERY: Duration = Duration::from_secs(6);

/// How often what each side can see is looked over.
const SPOT_EVERY: Duration = Duration::from_millis(250);

/// How often a side's squads and generals are looked over.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// World pixels a squad's place has to move before its soldiers are sent again:
/// a place moved every look was a walker that never settled.
const STIRS: f32 = 6.0;

/// World pixels a foe comes to a general before the marshal brings a squad back
/// to them.
const GUARDS_WITHIN: f32 = 160.0;

/// World pixels further off a fresh foe may be and still be gone for before one
/// that has a squad on it already.
const CROWDED: f32 = 96.0;

/// How little a squad's way may turn before its soldiers are sent again, as a
/// dot product: some ten degrees.
const TURNS: f32 = 0.985;

/// The battle's ground, from its `docs/mapdb` row: where it lies, where each
/// side forms up, and the ford and woods painted on it.
pub(crate) fn ground() -> &'static rareicon_world::field::Field {
    rareicon_world::field::field().expect("docs/mapdb holds the war field")
}

/// The middle of the battle's ground.
pub fn field() -> Vec2 {
    ground().middle()
}

/// World pixels from where a march last sent it within which a soldier is
/// keeping its place, and further than which it is behind and catches up:
/// the march's lead, a tile walked between two sendings, and some slack.
pub(crate) fn in_place() -> f32 {
    array::marching().near + rareicon_world::TILE_SIZE as f32 + mmorpg_net::dim2::HOLDS_STATION
}

fn send(posted: &mut Posted, to: Vec2) {
    let beat: Arc<[Vec2]> = Arc::from([to]);
    posted.0.post.at = to;
    posted.0.beat = beat.clone();
    posted.0.night = beat;
    posted.0.walks = (0, 1);
}

/// What an order does to a soldier, whoever gave it: to `to` now, out of any
/// fight, to the place in its file its beat will stand it at.
fn take_order(posted: &mut Posted, conduct: &mut Conduct, headway: &mut Headway, to: Vec2) {
    send(posted, to);
    conduct.march(posted.0.goal_behind(Some(to)).at);
    headway.sets_off();
}

/// Gives each connected player the side they hold, or else the first side
/// nobody holds. A player past the last side leads nothing and only watches,
/// and a kept body whose link is gone leads nothing either: there is nobody to
/// put the side on, though it keeps the side for them.
fn enlist(
    players: Query<(&PlayerId, &ControlledBy)>,
    links: Query<(), With<Connected>>,
    commanders: Query<&Commander>,
    mut held: ResMut<Held>,
    mut commands: Commands,
) {
    let mut led: Vec<u8> = commanders
        .iter()
        .map(|commander| commander.side)
        .chain(held.0.values().copied())
        .collect();
    for (id, control) in &players {
        if commanders.contains(control.owner) || !links.contains(control.owner) {
            continue;
        }
        let side = match held.0.get(&id.0) {
            Some(side) => *side,
            None => {
                let Some(side) = (0..SIDES).find(|side| !led.contains(side)) else {
                    continue;
                };
                led.push(side);
                held.0.insert(id.0, side);
                side
            }
        };
        commands.entity(control.owner).insert(Commander { side });
    }
}

/// A body as a commander's link holds it, not yet any general.
type Unseated = (
    Entity,
    &'static ControlledBy,
    Option<&'static Companion>,
    Option<&'static PlayerId>,
    &'static mut Health,
);

/// A body of a party that nothing has made a soldier yet.
type Unsworn = (Without<Soldier>, Or<(With<Companion>, With<PlayerId>)>);

/// A general's place as a stand-in keeps it.
type Seat = (
    Entity,
    &'static General,
    &'static Position,
    &'static Health,
    &'static Posted,
    &'static Conduct,
);

/// A commander's own body and party take the places of their side's stand-ins,
/// where they stand and as hurt as they are: a joiner relieves a side, and does
/// not raise the dead.
fn seat(
    commanders: Query<&Commander>,
    mut bodies: Query<Unseated, Unsworn>,
    stand_ins: Query<Seat, With<Soldier>>,
    mut commands: Commands,
) {
    for (body, control, companion, id, mut health) in &mut bodies {
        let Ok(commander) = commanders.get(control.owner) else {
            continue;
        };
        let Some((_, nth)) = crate::companions::kin(companion, id) else {
            continue;
        };
        let seat = stand_ins.iter().find(|(_, general, ..)| {
            **general
                == General {
                    side: commander.side,
                    nth,
                }
        });
        let Some((stand_in, general, at, kept, posted, conduct)) = seat else {
            continue;
        };
        let share = u32::from(health.max) * u32::from(kept.current) / u32::from(kept.max.max(1));
        health.current = share as u16;
        let number = array::number_of(nth);
        commands.entity(body).insert((
            *general,
            Soldier {
                side: commander.side,
                squad: number,
            },
            Rank(0),
            *at,
            posted.clone(),
            *conduct,
            Acts,
        ));
        commands.entity(body).remove::<Home>();
        commands.entity(stand_in).despawn();
    }
}

/// Generals whose commander's body went with its link, to stand in again.
#[derive(Resource, Default)]
struct Vacated(Vec<(General, Position, Health, Posted, Conduct)>);

type Leaving = (
    &'static General,
    &'static Position,
    &'static Health,
    &'static Posted,
    &'static Conduct,
);

fn vacate(
    gone: On<Remove<General>>,
    seated: Query<Leaving, With<ControlledBy>>,
    mustered: Option<Res<Mustered>>,
    mut vacated: ResMut<Vacated>,
) {
    if mustered.is_none() {
        return;
    }
    if let Ok((general, at, health, posted, conduct)) = seated.get(gone.entity) {
        vacated
            .0
            .push((*general, *at, *health, posted.clone(), *conduct));
    }
}

/// A stand-in takes the place of a commander's body that left, where it stood
/// and as hurt as it was, for the commander to take again on coming back.
fn restand(
    mut vacated: ResMut<Vacated>,
    generals: Query<&General>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    mut commands: Commands,
) {
    for (general, at, kept, posted, conduct) in vacated.0.drain(..) {
        if generals.iter().any(|one| *one == general) {
            continue;
        }
        let mut health = Health::full(*crate::companions::COMPANION_HEALTH);
        health.current =
            (u32::from(health.max) * u32::from(kept.current) / u32::from(kept.max.max(1))) as u16;
        let mut scout = posted.0.clone();
        scout.post.at = at.0;
        let band = commands.spawn_empty().id();
        let body = stand_watch(&mut commands, &mut parish, &mut allocator, scout, band);
        commands
            .entity(body)
            .insert((
                general,
                Soldier {
                    side: general.side,
                    squad: array::number_of(general.nth),
                },
                Rank(0),
                posted,
                conduct,
                health,
            ))
            .remove::<(MemberOf, ForTheWatch)>();
    }
}

/// A general's own conduct: keeps by the army, and strikes what reaches them.
fn general_conduct(post: Vec2) -> Conduct {
    let reach = rareicon_world::sheet::GUARD_REACH;
    Conduct {
        can: Can::FIGHT,
        ..Conduct::fighter(Style::Hold, reach, post, reach)
    }
}

/// Stands up `side`'s `nth` general behind the squads they lead. As hard to
/// kill as a commander's own, so the two sides play alike.
fn raise_general(
    commands: &mut Commands,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
    general: General,
    row: &Scout,
    band: Entity,
) {
    let facing = array::faces(general.side);
    let line = front_of(field(), general.side);
    let points = array::led_by(general.nth).map(|squad| {
        array::point(
            array::Shape::Line,
            line,
            facing,
            usize::from(squad),
            usize::from(array::squads()),
        )
    });
    let spot = array::behind(middle_of(points).unwrap_or(line), facing);
    let mut posted = Posted(row.clone());
    send(&mut posted, spot);
    let mut scout = posted.0;
    scout.hall = spot;
    let drilled = Posted(Scout {
        nth: 0,
        ..scout.clone()
    });
    let body = stand_watch(commands, parish, allocator, scout, band);
    commands
        .entity(body)
        .insert((
            general,
            Soldier {
                side: general.side,
                squad: array::number_of(general.nth),
            },
            Rank(0),
            drilled,
            general_conduct(spot),
            Health::full(*crate::companions::COMPANION_HEALTH),
        ))
        .remove::<(MemberOf, ForTheWatch)>();
}

/// Where a side's line stands, either side of the field's middle.
/// Where `side`'s line forms up, as its row puts it from the field's middle,
/// round `middle`.
fn front_of(middle: Vec2, side: u8) -> Vec2 {
    middle + ground().line(side) - ground().middle()
}

/// Where and as what [`raise_squad`] stands a squad.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Raised {
    pub(crate) side: u8,
    pub(crate) squad: u8,
    /// Its [`Squad`]'s number, which no other squad of the war shares.
    pub(crate) nth: u8,
    pub(crate) anchor: Vec2,
    pub(crate) facing: Vec2,
}

/// One squad and its first `count` soldiers on `places`, as the muster raises
/// every squad of a war.
pub(crate) fn raise_squad(
    commands: &mut Commands,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
    rows: &[Scout],
    raised: Raised,
    places: &[Vec2; SCOUTS],
    count: usize,
) -> Entity {
    let Raised {
        side,
        squad,
        nth,
        anchor,
        facing,
    } = raised;
    let led = commands
        .spawn((
            Squad {
                town: rows[0].town,
                nth,
            },
            Regiment::raised(side, squad, anchor, facing),
        ))
        .id();
    for nth in 0..count.min(SCOUTS) {
        let spot = array::of_rank(places, nth);
        let mut scout = rows[(usize::from(squad) + nth) % rows.len()].clone();
        let mut posted = Posted(scout.clone());
        send(&mut posted, spot);
        scout = posted.0;
        scout.hall = spot;
        let mut conduct = Conduct {
            ward: None,
            ..watch_of(&scout)
        };
        drill(&mut conduct, SquadStance::default());
        // Nought walks to its point, where the rest walk a file behind
        // it, and a soldier's point is already its own. Set after
        // `stand_watch`, which draws a squad's five faces off this.
        let drilled = Posted(Scout {
            nth: 0,
            ..scout.clone()
        });
        let body = stand_watch(commands, parish, allocator, scout, led);
        commands
            .entity(body)
            .insert((Soldier { side, squad }, Rank(nth as u8), drilled, conduct))
            .remove::<ForTheWatch>()
            .insert(Home(spot - facing * ROUTS_TO));
    }
    led
}

fn muster(
    players: Query<(), With<PlayerId>>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    mut commands: Commands,
) {
    if players.is_empty() {
        return;
    }
    commands.insert_resource(Mustered);
    commands.insert_resource(SideRooms::allocate(&mut allocator));
    let middle = field();
    let rows = rareicon_world::squad::squads();
    for side in 0..SIDES {
        let facing = array::faces(side);
        let band = commands.spawn_empty().id();
        for nth in 0..array::generals() {
            let general = General { side, nth };
            raise_general(
                &mut commands,
                &mut parish,
                &mut allocator,
                general,
                &rows[0],
                band,
            );
        }
        for squad in 0..array::squads() {
            let places = array::places(
                array::Shape::Line,
                front_of(middle, side),
                facing,
                usize::from(squad),
                usize::from(array::squads()),
            );
            let anchor = array::point(
                array::Shape::Line,
                front_of(middle, side),
                facing,
                usize::from(squad),
                usize::from(array::squads()),
            );
            let raised = Raised {
                side,
                squad,
                nth: side * array::squads() + squad,
                anchor,
                facing,
            };
            raise_squad(
                &mut commands,
                &mut parish,
                &mut allocator,
                &rows,
                raised,
                &places,
                SCOUTS,
            );
        }
    }
    outposts::raise(&mut commands, middle);
    info!("a war is mustered at {middle}");
}

/// Where in `order`'s list a soldier of `side` is named, which only its own
/// commander's order does.
fn heeds(order: &March, side: u8, soldier: &Soldier) -> Option<usize> {
    (soldier.side == side)
        .then(|| order.squads.iter().position(|one| *one == soldier.squad))
        .flatten()
}

/// A soldier as an order reaches it.
type Ranks = (
    &'static Soldier,
    &'static Rank,
    &'static Position,
    &'static mut Posted,
    &'static mut Conduct,
    &'static mut Headway,
);

/// A squad as an order reaches it.
type Commanded = (&'static mut Regiment, Has<Leaderless>);

/// Which of `side`'s squads hear nothing: those with their general down. The
/// gate a link's order passes; the marshal asks each squad as it goes.
fn deaf(regiments: &Query<Commanded>, side: u8) -> Vec<bool> {
    let mut deaf = vec![false; usize::from(array::squads())];
    for (regiment, leaderless) in regiments {
        if regiment.side == side
            && let Some(squad) = deaf.get_mut(usize::from(regiment.squad))
        {
            *squad = leaderless;
        }
    }
    deaf
}

/// Writes where `squad` of `side` was sent, for what stands by it: told to go
/// somewhere, it has nothing else to be about.
fn sent(regiments: &mut Query<Commanded>, side: u8, squad: u8, anchor: Vec2, facing: Vec2) {
    for (mut regiment, _) in regiments {
        if regiment.side == side && regiment.squad == squad {
            regiment.word = Word::Stand;
            regiment.anchor = anchor;
            regiment.point = anchor;
            regiment.facing = facing;
            regiment.aim = None;
            regiment.ranks = 0;
        }
    }
}

/// Carries `order` out, which from a link that leads nothing moves nobody. A
/// long one raises a [`Banner`] to walk the army there in its shape; a short
/// one sends each body straight to its place, under a banner standing at its
/// goal, so a march queued after it waits until it is walked.
fn obey(
    order: &March,
    commander: Option<&Commander>,
    soldiers: &mut Query<Ranks>,
    regiments: &mut Query<Commanded>,
    banners: &mut Query<(Entity, &mut Banner)>,
    commands: &mut Commands,
    round: Option<beats::Round>,
) {
    let Some(commander) = commander else {
        return;
    };
    let side = commander.side;
    let deaf = deaf(regiments, side);
    let hearing: Vec<u8> = order
        .squads
        .iter()
        .copied()
        .filter(|squad| !deaf.get(usize::from(*squad)).copied().unwrap_or(false))
        .collect();
    let order = &March {
        squads: hearing,
        ..order.clone()
    };
    let mut named = vec![(Vec2::ZERO, 0.0); order.squads.len()];
    for (soldier, _, at, ..) in soldiers.iter() {
        if let Some(nth) = heeds(order, side, soldier) {
            named[nth] = (named[nth].0 + at.0, named[nth].1 + 1.0);
        }
    }
    let present: Vec<(u8, Vec2)> = order
        .squads
        .iter()
        .zip(&named)
        .filter(|(_, (_, count))| *count > 0.0)
        .map(|(squad, (sum, count))| (*squad, *sum / *count))
        .collect();
    if order.queued {
        if let Some(rest) = queue_up(order, side, &present, banners, regiments, commands) {
            obey(
                &rest,
                Some(commander),
                soldiers,
                regiments,
                banners,
                commands,
                round,
            );
        }
        return;
    }
    if let Some(foe) = order.foe {
        let present: Vec<u8> = present.iter().map(|(squad, _)| *squad).collect();
        leave_banners(banners, commands, side, &present);
        go_at(side, &present, foe, soldiers, regiments);
        return;
    }
    let to = array::open_near(order.to);
    let squads: Vec<Vec2> = named
        .iter()
        .filter(|(_, count)| *count > 0.0)
        .map(|(sum, count)| *sum / *count)
        .collect();
    let Some(army) = middle_of(squads.iter().copied()) else {
        return;
    };
    let shape = order.shape;
    // A round is walked by its banner however short its first leg.
    let walks = array::walks(army, to) || round.is_some();
    let (facing, ends) = array::headings(army, to, order.facing, side);
    let mut dealt = array::dealt(shape, &squads, facing).into_iter();
    let places: Vec<usize> = named
        .iter()
        .map(|(_, count)| match *count > 0.0 {
            true => dealt.next().unwrap_or(0),
            false => 0,
        })
        .collect();
    leave_banners(banners, commands, side, &order.squads);
    let count = squads.len();
    let from = match walks {
        true => army,
        false => to,
    };
    let mut stands = vec![None; places.len()];
    for (soldier, rank, _, mut posted, mut conduct, mut headway) in soldiers {
        if let Some(nth) = heeds(order, side, soldier) {
            let stands = stands[nth]
                .get_or_insert_with(|| array::places(shape, from, facing, places[nth], count));
            let spot = array::of_rank(stands, usize::from(rank.0));
            take_order(&mut posted, &mut conduct, &mut headway, spot);
        }
    }
    for (nth, squad) in order.squads.iter().enumerate() {
        let anchor = array::point(shape, to, ends, places[nth], count);
        sent(regiments, side, *squad, anchor, ends);
    }
    let squads = order
        .squads
        .iter()
        .zip(&places)
        .zip(&named)
        .filter(|(_, (_, count))| *count > 0.0)
        .map(|((squad, place), _)| (*squad, *place))
        .collect();
    commands.spawn(Banner {
        side,
        squads,
        count,
        shape,
        walks: shape,
        at: from,
        goal: to,
        facing,
        turns_to: order.facing,
        then: Vec::new(),
        sent_from: from,
        waited: 0.0,
        engages: order.engages,
        halted: false,
        foe: None,
        home: outriders::home_of(order.squads.iter().copied(), army, round.is_some()),
        round,
    });
}

/// What a queued order finds a squad at.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Busy {
    /// Under this banner.
    Under(Entity),
    /// At this one of the enemy's, under no banner.
    At(u8),
    /// Nothing that ends: the order goes at once.
    Free,
}

/// Adds the queued `order` after whatever each of `present`, by number and
/// where it stands, is at, and takes nothing from any of them. What is left of
/// it, for the squads with nothing to wait for, goes at once.
fn queue_up(
    order: &March,
    side: u8,
    present: &[(u8, Vec2)],
    banners: &mut Query<(Entity, &mut Banner)>,
    regiments: &Query<Commanded>,
    commands: &mut Commands,
) -> Option<March> {
    let mut groups: Vec<(Busy, Vec<(u8, Vec2)>)> = Vec::new();
    for (squad, at) in present {
        let under = banners
            .iter()
            .find(|(_, banner)| banner.leads(side, *squad).is_some());
        let word = regiments
            .iter()
            .find(|(one, _)| one.side == side && one.squad == *squad)
            .map(|(one, _)| one.word);
        let busy = match (under, word) {
            (Some((banner, _)), _) => Busy::Under(banner),
            (None, Some(Word::Attack(foe))) => Busy::At(foe),
            _ => Busy::Free,
        };
        match groups.iter_mut().find(|(one, _)| *one == busy) {
            Some((_, squads)) => squads.push((*squad, *at)),
            None => groups.push((busy, vec![(*squad, *at)])),
        }
    }
    let stands: Vec<&[(u8, Vec2)]> = groups.iter().map(|(_, one)| one.as_slice()).collect();
    let goals = side_by_side(order, side, &stands);
    let mut rest = None;
    for ((busy, squads), to) in groups.into_iter().zip(goals) {
        let squads: Vec<u8> = squads.into_iter().map(|(squad, _)| squad).collect();
        let leg = Leg {
            goal: array::open_near(to),
            shape: order.shape,
            turns_to: order.facing,
            engages: order.engages,
            foe: order.foe,
        };
        match busy {
            Busy::Under(banner) => {
                if let Ok((_, mut banner)) = banners.get_mut(banner) {
                    hold(&mut banner, &squads, leg, commands);
                }
            }
            Busy::At(foe) => hold_attack(side, &squads, foe, leg, regiments, commands),
            Busy::Free => {
                rest = Some(March {
                    squads,
                    to,
                    queued: false,
                    ..order.clone()
                });
            }
        }
    }
    rest
}

/// Where each of `groups` of squads, which come to `order`'s goal apart, is
/// sent: side by side in its shape, for all sent to one spot would be a heap.
fn side_by_side(order: &March, side: u8, groups: &[&[(u8, Vec2)]]) -> Vec<Vec2> {
    let points = |group: &[(u8, Vec2)]| middle_of(group.iter().map(|(_, at)| *at));
    let middles: Vec<Vec2> = groups.iter().filter_map(|group| points(group)).collect();
    let army = middle_of(
        groups
            .iter()
            .flat_map(|group| group.iter().map(|(_, at)| *at)),
    );
    let Some(army) = army.filter(|_| groups.len() > 1) else {
        return vec![order.to; groups.len()];
    };
    let to = array::open_near(order.to);
    let (walks, ends) = array::headings(army, to, order.facing, side);
    let places = array::dealt(order.shape, &middles, walks);
    let count = groups.iter().map(|group| group.len()).sum();
    let at = |nth| array::point(order.shape, to, ends, nth, count);
    groups
        .iter()
        .zip(&places)
        .map(|(group, place)| {
            let before = groups.iter().zip(&places).filter(|(_, one)| *one < place);
            let first: usize = before.map(|(one, _)| one.len()).sum();
            match order.shape {
                // A column's head stands on its goal, not its middle.
                array::Shape::Column => at(first),
                array::Shape::Line | array::Shape::Wedge => {
                    middle_of((first..first + group.len()).map(at)).unwrap_or(to)
                }
            }
        })
        .collect()
}

/// Puts `leg` after all `banner` holds, for `squads` of it. Squads that are
/// only part of it part from it first, keeping its marches to go, so the rest
/// go on as they were told. One past the queue's length is dropped.
fn hold(banner: &mut Banner, squads: &[u8], leg: Leg, commands: &mut Commands) {
    if banner.then.len() >= array::marching().queue {
        return;
    }
    let add = |banner: &mut Banner| {
        // Told to attack, outriders do not turn home at the sight of the enemy.
        if leg.foe.is_some() {
            banner.home = None;
        }
        banner.then.push(leg);
    };
    if banner.squads.len() > squads.len() {
        let mut part = banner.clone();
        part.squads.retain(|(squad, _)| squads.contains(squad));
        banner.squads.retain(|(squad, _)| !squads.contains(squad));
        banner.waited = 0.0;
        part.waited = 0.0;
        add(&mut part);
        commands.spawn(part);
    } else {
        add(banner);
    }
}

/// Raises a banner over `squads` of `side`, at the enemy's `foe` and under
/// none, to hold `leg` until that one is gone.
fn hold_attack(
    side: u8,
    squads: &[u8],
    foe: u8,
    leg: Leg,
    regiments: &Query<Commanded>,
    commands: &mut Commands,
) {
    let named: Vec<&Regiment> = regiments
        .iter()
        .map(|(regiment, _)| regiment)
        .filter(|one| one.side == side && squads.contains(&one.squad))
        .collect();
    let Some(at) = middle_of(named.iter().map(|one| one.point)) else {
        return;
    };
    commands.spawn(Banner {
        side,
        squads: named.iter().map(|one| one.squad).zip(0..).collect(),
        count: named.len(),
        shape: leg.shape,
        walks: leg.shape,
        at,
        goal: at,
        facing: named[0].facing,
        turns_to: None,
        then: vec![leg],
        sent_from: at,
        waited: 0.0,
        engages: false,
        halted: false,
        foe: Some(foe),
        round: None,
        home: None,
    });
}

/// Sends `squads` of `side` at the enemy's `foe`, off any march.
fn go_at(
    side: u8,
    squads: &[u8],
    foe: u8,
    soldiers: &mut Query<Ranks>,
    regiments: &mut Query<Commanded>,
) {
    for (soldier, _, _, _, mut conduct, _) in soldiers.iter_mut() {
        if soldier.side == side && squads.contains(&soldier.squad) {
            conduct.in_step = None;
            if matches!(conduct.goal, Goal::March(_)) {
                conduct.goal = Goal::Idle;
            }
        }
    }
    for (mut regiment, _) in regiments.iter_mut() {
        if regiment.side == side && squads.contains(&regiment.squad) {
            regiment.word = Word::Attack(foe);
        }
    }
}

/// Takes `squads` of `side` out of whatever march they were under: told
/// something new, a squad leaves its banner, and a banner left with none goes.
fn leave_banners(
    banners: &mut Query<(Entity, &mut Banner)>,
    commands: &mut Commands,
    side: u8,
    squads: &[u8],
) {
    for (entity, mut banner) in banners.iter_mut() {
        if banner.side != side {
            continue;
        }
        let before = banner.squads.len();
        banner.squads.retain(|(squad, _)| !squads.contains(squad));
        if banner.squads.is_empty() {
            commands.entity(entity).despawn();
        } else if banner.squads.len() != before {
            banner.waited = 0.0;
        }
    }
}

/// Whether a body counts toward a march waiting on it: one fighting, down or
/// given up on its way is left out, so it does not hold an army.
fn keeps_up(conduct: &Conduct, headway: &Headway) -> bool {
    matches!(conduct.goal, Goal::March(_) | Goal::Idle) && headway.gave_up_on().is_none()
}

/// Sets `banner` off on its next march from where its point stands: faced
/// the new way, its squads dealt their places again by where they stand, so
/// none cross as it turns, and each squad told where it now ends.
fn next_leg(banner: &mut Banner, regiments: &mut Query<Commanded>) {
    let leg = banner.then.remove(0);
    banner.facing = array::facing(banner.at, leg.goal, banner.ends_facing());
    banner.goal = leg.goal;
    banner.shape = leg.shape;
    banner.turns_to = leg.turns_to;
    banner.engages = leg.engages;
    banner.foe = None;
    banner.count = banner.squads.len();
    banner.deal(leg.shape, regiments);
    banner.waited = 0.0;
}

/// Sets `banner` off on what it holds next, a march or an attack.
fn go_on(banner: &mut Banner, soldiers: &mut Query<Ranks>, regiments: &mut Query<Commanded>) {
    let Some(foe) = banner.then.first().and_then(|leg| leg.foe) else {
        next_leg(banner, regiments);
        return;
    };
    banner.then.remove(0);
    banner.foe = Some(foe);
    banner.engages = false;
    banner.waited = 0.0;
    let squads: Vec<u8> = banner.squads.iter().map(|(squad, _)| *squad).collect();
    go_at(banner.side, &squads, foe, soldiers, regiments);
}

/// The bodies of one squad of one side.
#[derive(Default)]
struct Roll {
    bodies: Vec<Entity>,
    /// Whether any of them has not fallen.
    living: bool,
}

/// Every soldier there is, by side and squad.
fn rolls(soldiers: &Query<(Entity, &Soldier, Has<Fallen>)>) -> HashMap<(u8, u8), Roll> {
    let mut rolls = HashMap::<(u8, u8), Roll>::default();
    for (body, soldier, fallen) in soldiers {
        let roll = rolls.entry((soldier.side, soldier.squad)).or_default();
        roll.bodies.push(body);
        roll.living |= !fallen;
    }
    rolls
}

/// Walks every march's point on by `seconds`, while enough of its bodies are
/// near their places, and sends its squads on as it goes. One that has waited
/// too long on its bodies goes straight to its goal. At a goal with another
/// march after it, it turns and goes on. One at a foe waits until none of its
/// squads is, and goes on from where they stand then.
#[allow(clippy::too_many_arguments)]
fn advance_banners(
    seconds: f32,
    banners: &mut Query<(Entity, &mut Banner)>,
    soldiers: &mut Query<Ranks>,
    army: &Query<(Entity, &Soldier, Has<Fallen>)>,
    regiments: &mut Query<Commanded>,
    holders: &HashMap<u8, u8>,
    told: &mut Vec<(u8, StopLost)>,
    commands: &mut Commands,
) {
    if banners.is_empty() {
        return;
    }
    let rule = array::marching();
    let rolls = rolls(army);
    for (entity, mut banner) in banners.iter_mut() {
        // A round is kept through a fight or a fall, but a squad wiped out
        // walks it no more, and nothing else would take its banner down.
        if banner.round.is_some()
            && !banner.squads.iter().any(|(squad, _)| {
                rolls
                    .get(&(banner.side, *squad))
                    .is_some_and(|roll| roll.living)
            })
        {
            commands.entity(entity).despawn();
            continue;
        }
        // Its bodies are in a fight it stopped for, and would count as none.
        if banner.halted {
            continue;
        }
        if let Some(foe) = banner.foe {
            let left: Vec<(Word, Vec2)> = regiments
                .iter()
                .filter(|(one, _)| {
                    banner.leads(one.side, one.squad).is_some()
                        && rolls
                            .get(&(one.side, one.squad))
                            .is_some_and(|roll| roll.living)
                })
                .map(|(one, _)| (one.word, one.anchor))
                .collect();
            if left.iter().any(|(word, _)| *word == Word::Attack(foe)) {
                continue;
            }
            let over = banner.then.is_empty() && banner.round.is_none();
            let Some(here) = middle_of(left.iter().map(|(_, at)| *at)).filter(|_| !over) else {
                commands.entity(entity).despawn();
                continue;
            };
            banner.foe = None;
            banner.at = here;
            banner.goal = here;
            banner.sent_from = Vec2::INFINITY;
            banner.waited = 0.0;
            if !banner.then.is_empty() {
                go_on(&mut banner, soldiers, regiments);
            }
            if banner.foe.is_some() {
                continue;
            }
            // Ordered on, out of any other fight: one with every body still in
            // a fight counts none as keeping up, and is ended.
            for (squad, place) in &banner.squads {
                let Some(roll) = rolls.get(&(banner.side, *squad)) else {
                    continue;
                };
                let slot = banner.slots(here, *place);
                let mut bodies = soldiers.iter_many_mut(&roll.bodies).matched();
                while let Some((_, rank, _, mut posted, mut conduct, mut headway)) =
                    bodies.fetch_next()
                {
                    let spot = slot(usize::from(rank.0));
                    take_order(&mut posted, &mut conduct, &mut headway, spot);
                }
            }
            continue;
        }
        let (mut able, mut near) = (0_usize, 0_usize);
        for (squad, place) in &banner.squads {
            let Some(roll) = rolls.get(&(banner.side, *squad)) else {
                continue;
            };
            let slot = banner.slots(banner.at, *place);
            for (_, rank, at, _, conduct, headway) in soldiers.iter_many(&roll.bodies).matched() {
                if !keeps_up(conduct, headway) {
                    continue;
                }
                able += 1;
                if at.0.distance(slot(usize::from(rank.0))) <= rule.near {
                    near += 1;
                }
            }
        }
        if able == 0 {
            // Every body of a round is in a fight or down: it is taken up
            // again after, not ended.
            if banner.round.is_none() {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let ready = near as f32 >= rule.ready * able as f32;
        if ready {
            banner.waited = 0.0;
            let pace = banner.pace() * seconds;
            banner.at = banner.at.move_towards(banner.goal, pace);
        } else {
            banner.waited += seconds;
            if banner.waited >= rule.waits {
                banner.at = banner.goal;
            }
        }
        // There once its bodies are, not only its point: a short march's
        // point stands at its goal from the first.
        let mut arrived = banner.at == banner.goal && (ready || banner.waited >= rule.waits);
        if arrived
            && banner.then.is_empty()
            && let Some(home) = banner.home.take()
        {
            let shape = banner.shape;
            banner.then.push(Leg {
                goal: home,
                shape,
                turns_to: None,
                engages: false,
                foe: None,
            });
        }
        if arrived && banner.then.is_empty() && beats::go_round(&mut banner, seconds, holders, told)
        {
            continue;
        }
        let tile = rareicon_world::TILE_SIZE as f32;
        if arrived && !banner.then.is_empty() {
            go_on(&mut banner, soldiers, regiments);
            if banner.foe.is_some() {
                continue;
            }
            arrived = false;
        } else if !arrived && banner.at.distance(banner.sent_from) < tile {
            continue;
        }
        if arrived {
            banner.facing = banner.ends_facing();
        }
        let walks = match arrived {
            true => banner.shape,
            false => {
                let ahead = banner.at.move_towards(banner.goal, array::lining().across);
                array::walks_as(banner.shape, banner.at, ahead, banner.facing, banner.count)
            }
        };
        if walks != banner.walks || (arrived && banner.turns_to.take().is_some()) {
            banner.deal(walks, regiments);
        }
        banner.sent_from = banner.at;
        let (lead, pace) = (banner.lead(rule.near), banner.pace());
        for (squad, place) in &banner.squads {
            let Some(roll) = rolls.get(&(banner.side, *squad)) else {
                continue;
            };
            let slot = banner.slots(lead, *place);
            let mut bodies = soldiers.iter_many_mut(&roll.bodies).matched();
            while let Some((_, rank, _, mut posted, mut conduct, mut headway)) = bodies.fetch_next()
            {
                let spot = slot(usize::from(rank.0));
                match arrived {
                    true => take_order(&mut posted, &mut conduct, &mut headway, spot),
                    false if keeps_up(&conduct, &headway) => {
                        send(&mut posted, spot);
                        conduct.march(posted.0.goal_behind(Some(spot)).at);
                        conduct.in_step = Some(pace);
                    }
                    false => {}
                }
            }
        }
        let (shape, facing, count) = (banner.walks, banner.facing, banner.count);
        for (mut regiment, _) in regiments.iter_mut() {
            if let Some(place) = banner.leads(regiment.side, regiment.squad) {
                regiment.point = array::point(shape, lead, facing, place, count);
            }
        }
        if arrived && banner.round.is_none() {
            commands.entity(entity).despawn();
        }
    }
}

/// Keeps only squads there are, each once.
fn each_once(squads: &mut Vec<u8>) {
    let mut named = vec![false; usize::from(array::squads())];
    squads.retain(|squad| {
        named
            .get_mut(usize::from(*squad))
            .is_some_and(|named| !std::mem::replace(named, true))
    });
}

/// `order` as a link's word is taken: to somewhere on the field round `middle`,
/// for squads there are, each named once. A line's width is its length, so
/// squads named for nothing would stand the real ones off past any field.
fn heard(mut order: March, middle: Vec2) -> Option<March> {
    order.to = held(order.to, middle)?;
    order.facing = order.facing.and_then(Vec2::try_normalize);
    if order.foe.is_some_and(|foe| !is_somebody(foe)) {
        return None;
    }
    each_once(&mut order.squads);
    Some(order)
}

/// Whether a side has a squad or a general of this number.
fn is_somebody(number: u8) -> bool {
    number < array::number_of(array::generals())
}

/// `order` as a link's word is taken: for squads there are, of somebody there is.
fn word_heard(mut order: WarOrder) -> Option<WarOrder> {
    each_once(&mut order.squads);
    match order.word {
        WarWord::Attack(number) => is_somebody(number).then_some(order),
        WarWord::Guard(general) => (general < array::generals()).then_some(order),
        WarWord::FallIn(with) => (with < array::squads()).then_some(order),
        WarWord::Hold | WarWord::Stop | WarWord::Stance(_) => Some(order),
    }
}

/// What a [`SquadStance`] asks of a soldier of the squad. Which foe a squad goes
/// for is [`aim_of`]'s; only one that casts fights by its own ranges.
pub(crate) fn drill(conduct: &mut Conduct, stance: SquadStance) {
    let drill = stance.drill();
    let leash = drill.leash.max(crate::conduct::act::CASTS_FROM);
    conduct.leash = leash;
    conduct.answers = leash;
    conduct.lets_go = drill.lets_go;
    conduct.can = match drill.tends {
        true => Can::FIGHT.union(Can::TEND),
        false => Can::FIGHT,
    };
    if conduct.style != Style::Cast {
        conduct.style = Style::Hold;
    }
}

/// Carries `order` out for `side`.
fn carry(
    order: &WarOrder,
    side: u8,
    soldiers: &mut Query<Ranks>,
    regiments: &mut Query<Commanded>,
    generals: &Query<&General, Up>,
    banners: &mut Query<(Entity, &mut Banner)>,
    commands: &mut Commands,
) {
    if let WarWord::Guard(nth) = order.word
        && !generals.iter().any(|one| *one == General { side, nth })
    {
        return;
    }
    let deaf = deaf(regiments, side);
    let hears = |squad: u8| {
        order.squads.contains(&squad) && !deaf.get(usize::from(squad)).copied().unwrap_or(false)
    };
    if let WarWord::FallIn(with) = order.word {
        let heard: Vec<u8> = order
            .squads
            .iter()
            .copied()
            .filter(|one| *one != with && hears(*one))
            .collect();
        fall_in(side, with, &heard, soldiers, regiments, banners, commands);
        return;
    }
    if !matches!(order.word, WarWord::Stance(_)) {
        let heard: Vec<u8> = order
            .squads
            .iter()
            .copied()
            .filter(|one| hears(*one))
            .collect();
        leave_banners(banners, commands, side, &heard);
    }
    let mut bodies = vec![(Vec2::ZERO, 0_usize); usize::from(array::squads())];
    for (soldier, _, at, _, mut conduct, _) in soldiers.iter_mut() {
        if soldier.side != side || !hears(soldier.squad) {
            continue;
        }
        let (sum, count) = &mut bodies[usize::from(soldier.squad)];
        *sum += at.0;
        *count += 1;
        if !matches!(order.word, WarWord::Stance(_)) {
            conduct.in_step = None;
        }
        match order.word {
            WarWord::Stance(stance) => drill(&mut conduct, stance),
            _ if matches!(conduct.goal, Goal::March(_)) => conduct.goal = Goal::Idle,
            _ => {}
        }
    }
    for (mut regiment, _) in regiments.iter_mut() {
        if regiment.side != side || !hears(regiment.squad) {
            continue;
        }
        match order.word {
            WarWord::Attack(number) => regiment.word = Word::Attack(number),
            WarWord::Guard(nth) => regiment.word = Word::Guard(nth),
            WarWord::Stance(stance) => regiment.stance = stance,
            WarWord::Hold | WarWord::Stop => {
                let (sum, count) = bodies[usize::from(regiment.squad)];
                if count > 0 {
                    let middle = sum / count as f32;
                    regiment.anchor = array::point_of(middle, regiment.facing, count);
                }
                regiment.word = match order.word {
                    WarWord::Hold => Word::Hold,
                    _ => Word::Stand,
                };
            }
            WarWord::FallIn(_) => {}
        }
    }
}

/// Puts `squads` of `side` with `with`: under its march if it is on one,
/// dealt places in its shape there, or else in a line with it where it stands,
/// facing as it faces.
fn fall_in(
    side: u8,
    with: u8,
    squads: &[u8],
    soldiers: &mut Query<Ranks>,
    regiments: &mut Query<Commanded>,
    banners: &mut Query<(Entity, &mut Banner)>,
    commands: &mut Commands,
) {
    if squads.is_empty() {
        return;
    }
    leave_banners(banners, commands, side, squads);
    let marching = banners
        .iter_mut()
        .find(|(_, banner)| banner.leads(side, with).is_some());
    if let Some((_, mut banner)) = marching {
        banner.squads.extend(squads.iter().map(|squad| (*squad, 0)));
        if !squads.iter().all(|squad| array::rides_out(*squad)) {
            banner.home = None;
        }
        banner.count = banner.squads.len();
        banner.waited = 0.0;
        if let Some(foe) = banner.foe {
            go_at(side, squads, foe, soldiers, regiments);
            return;
        }
        banner.sent_from = Vec2::INFINITY;
        let walks = banner.walks;
        banner.deal(walks, regiments);
        for (soldier, _, _, _, mut conduct, _) in soldiers.iter_mut() {
            if soldier.side == side
                && squads.contains(&soldier.squad)
                && matches!(conduct.goal, Goal::March(_))
            {
                conduct.goal = Goal::Idle;
            }
        }
        return;
    }
    let Some((to, facing)) = regiments
        .iter()
        .find(|(one, _)| one.side == side && one.squad == with)
        .map(|(one, _)| (one.anchor, one.facing))
    else {
        return;
    };
    let order = March {
        squads: std::iter::once(with)
            .chain(squads.iter().copied())
            .collect(),
        to,
        queued: false,
        shape: array::Shape::Line,
        facing: Some(facing),
        engages: false,
        foe: None,
    };
    obey(
        &order,
        Some(&Commander { side }),
        soldiers,
        regiments,
        banners,
        commands,
        None,
    );
}

fn orders(
    mut links: Query<(&mut MessageReceiver<WarOrder>, Option<&Commander>)>,
    mut soldiers: Query<Ranks>,
    mut regiments: Query<Commanded>,
    generals: Query<&General, Up>,
    mut banners: Query<(Entity, &mut Banner)>,
    mut commands: Commands,
) {
    for (mut link, commander) in &mut links {
        for order in link.receive() {
            if let Some((order, commander)) = word_heard(order).zip(commander) {
                carry(
                    &order,
                    commander.side,
                    &mut soldiers,
                    &mut regiments,
                    &generals,
                    &mut banners,
                    &mut commands,
                );
            }
        }
    }
}

/// Marches a link may have waiting, one carried out a frame: a march and a
/// few shift-queued behind it, not a flood that grows by every frame's sending.
const WAITS_AT_MOST: usize = 16;

fn march(
    mut links: Query<(Entity, &mut MessageReceiver<March>)>,
    commanders: Query<&Commander>,
    mut soldiers: Query<Ranks>,
    mut regiments: Query<Commanded>,
    mut banners: Query<(Entity, &mut Banner)>,
    mut commands: Commands,
    mut waiting: Local<Vec<(Entity, March)>>,
) {
    waiting.retain(|(link, _)| links.contains(*link));
    for (link, mut receiver) in &mut links {
        let room =
            WAITS_AT_MOST.saturating_sub(waiting.iter().filter(|(one, _)| *one == link).count());
        let heard: Vec<March> = receiver.receive().collect();
        if heard.len() > room {
            warn!(
                "{link} sent {} marches with room for {room}; the rest are dropped",
                heard.len()
            );
        }
        waiting.extend(heard.into_iter().take(room).map(|order| (link, order)));
    }
    marches(
        &mut waiting,
        &commanders,
        &mut soldiers,
        &mut regiments,
        &mut banners,
        &mut commands,
    );
}

/// Carries out the first march each link has waiting and keeps the rest for
/// the next run. A banner raised now is only there once this run's commands
/// land, and a march queued behind it in the same run found none and went at
/// once: a march and a shift-queued one after it often arrive together.
fn marches(
    waiting: &mut Vec<(Entity, March)>,
    commanders: &Query<&Commander>,
    soldiers: &mut Query<Ranks>,
    regiments: &mut Query<Commanded>,
    banners: &mut Query<(Entity, &mut Banner)>,
    commands: &mut Commands,
) {
    let mut told: Vec<Entity> = Vec::new();
    waiting.retain(|(link, order)| {
        if told.contains(link) {
            return true;
        }
        told.push(*link);
        if let Some(order) = heard(order.clone(), field()) {
            let commander = commanders.get(*link).ok();
            obey(
                &order, commander, soldiers, regiments, banners, commands, None,
            );
        }
        false
    });
}

#[allow(clippy::too_many_arguments)]
fn advance(
    time: Res<Time>,
    mut banners: Query<(Entity, &mut Banner)>,
    mut soldiers: Query<Ranks>,
    army: Query<(Entity, &Soldier, Has<Fallen>)>,
    mut regiments: Query<Commanded>,
    outposts: Query<&outposts::Outpost>,
    mut links: Query<(&Commander, &mut MessageSender<StopLost>)>,
    mut commands: Commands,
) {
    let mut told = Vec::new();
    advance_banners(
        time.delta_secs(),
        &mut banners,
        &mut soldiers,
        &army,
        &mut regiments,
        &beats::holders(outposts.iter()),
        &mut told,
        &mut commands,
    );
    beats::tell(told, &mut links);
}

/// A general on their feet: one down leads nobody until they are lifted.
type Up = (Without<Fallen>, Without<Downed>);

/// Marks every squad whose general is down, and unmarks one whose general got
/// up.
fn rally(
    generals: Query<&General, Up>,
    regiments: Query<(Entity, &Regiment, Has<Leaderless>)>,
    mut commands: Commands,
) {
    for (squad, regiment, leaderless) in &regiments {
        let led = generals
            .iter()
            .any(|general| general.side == regiment.side && general.nth == regiment.general);
        match (led, leaderless) {
            (false, false) => {
                commands.entity(squad).insert(Leaderless);
            }
            (true, true) => {
                commands.entity(squad).remove::<Leaderless>();
            }
            _ => {}
        }
    }
}

/// Keeps every general behind the squads they lead, where those were sent. A
/// general walks; one left with no squads stands where they are.
fn stand_generals(regiments: Query<&Regiment>, mut generals: Query<(&General, &mut Posted), Up>) {
    let tile = rareicon_world::TILE_SIZE as f32;
    for (general, mut posted) in &mut generals {
        // Their own guard is left out, or it and they walk each other about.
        let led = || {
            regiments.iter().filter(|one| {
                one.side == general.side
                    && one.general == general.nth
                    && one.standing > 0
                    && one.word != Word::Guard(general.nth)
            })
        };
        let Some(line) = middle_of(led().map(|one| one.point)) else {
            continue;
        };
        let facing = led()
            .fold(Vec2::ZERO, |all, one| all + one.facing)
            .normalize_or(array::faces(general.side));
        let spot = array::open_near(array::behind(line, facing));
        if posted.0.post.at.distance(spot) > tile {
            send(&mut posted, spot);
        }
    }
}

/// One of a side's soldiers still up.
type Standing = (With<MemberOf>, Without<Fallen>, Without<Downed>);

/// Which of `foes`, by number and where it stands, `regiment` at `here` goes at
/// now. An order to attack holds wherever the foe goes. A leaderless squad that
/// goes looking for a fight has nobody to tell it where to stop: it looks
/// anywhere, or the last of two armies could stand apart for good. A squad
/// that stands where it won runs down a foe that is `running`, however far
/// from where it was sent, or a rout is only a rest.
fn aim_of(
    regiment: &Regiment,
    here: Vec2,
    leaderless: bool,
    foes: impl Iterator<Item = (u8, Vec2)> + Clone,
    running: impl Fn(u8) -> bool,
) -> Option<u8> {
    let drill = regiment.stance.drill();
    let loose = leaderless && !regiment.stance.comes_back();
    let (notice, leash) = match loose {
        true => (f32::INFINITY, f32::INFINITY),
        false => (drill.notice, drill.leash),
    };
    match regiment.word {
        Word::Hold => return None,
        Word::Attack(number) => return Some(number),
        Word::Stand | Word::Guard(_) => {}
    }
    let pursues = !regiment.stance.comes_back();
    let in_reach = |number: u8, there: Vec2, slack: f32| {
        (pursues && running(number)) || regiment.anchor.distance(there) <= leash + slack
    };
    let kept = regiment
        .aim
        .and_then(|aim| foes.clone().find(|(number, _)| *number == aim))
        .filter(|(number, there)| notice > 0.0 && in_reach(*number, *there, drill.lets_go));
    kept.or_else(|| {
        foes.filter(|(number, there)| {
            here.distance(*there) <= notice && in_reach(*number, *there, 0.0)
        })
        .min_by(|(one, at), (other, there)| {
            here.distance_squared(*at)
                .total_cmp(&here.distance_squared(*there))
                .then(one.cmp(other))
        })
    })
    .map(|(number, _)| number)
}

/// Which place of a squad the soldier of `rank` stands, of `ranks` on their
/// feet: the front fills first, so the rear rank steps up into a gap and a
/// squad's line stays a line for as long as it has three.
fn dealt(ranks: u8, rank: u8) -> usize {
    (ranks & ((1 << rank) - 1)).count_ones() as usize
}

/// What one look saw of a squad.
#[derive(Clone, Copy, Debug, Default)]
struct Sighted {
    sum: Vec2,
    count: u8,
    ranks: u8,
    marching: bool,
}

/// Where a squad is to stand, once it has moved enough to be worth sending.
#[derive(Clone, Copy, Debug)]
struct Stands {
    places: [Vec2; rareicon_world::squad::SCOUTS],
    ranks: u8,
}

/// Looks over every squad: what it is at, and where that puts its point. The
/// soldiers go to their places by their beat, so a squad comes to a fight as a
/// squad, and a squad on the march is left to it.
#[allow(clippy::too_many_arguments)]
fn engage(
    mut regiments: Query<(
        Entity,
        &mut Regiment,
        Has<Leaderless>,
        Option<&rareicon_world::heart::Heart>,
    )>,
    mut soldiers: Query<(Ranks, &MemberOf), Standing>,
    generals: Query<(&General, &Position), Up>,
    mut sighted: Local<EntityHashMap<Sighted>>,
    mut stands: Local<EntityHashMap<Stands>>,
    mut places: Local<HashMap<(u8, u8), Vec2>>,
    mut aims: Local<HashMap<(u8, u8), u8>>,
    taking: Option<Res<outriders::Taking>>,
) {
    sighted.clear();
    stands.clear();
    places.clear();
    aims.clear();
    let running: bevy::platform::collections::HashSet<(u8, u8)> = regiments
        .iter()
        .filter(|(.., heart)| heart.is_some_and(|heart| heart.broken()))
        .map(|(_, regiment, ..)| (regiment.side, regiment.squad))
        .collect();
    for ((_, rank, at, _, conduct, _), member) in &soldiers {
        if !regiments.contains(member.0) {
            continue;
        }
        let seen = sighted.entry(member.0).or_default();
        seen.sum += at.0;
        seen.count += 1;
        seen.ranks |= 1 << rank.0;
        seen.marching |= matches!(conduct.goal, Goal::March(_));
    }
    for (squad, mut regiment, ..) in &mut regiments {
        let key = (regiment.side, regiment.squad);
        let seen = sighted.get(&squad).copied().unwrap_or_default();
        if regiment.standing != seen.count {
            regiment.standing = seen.count;
        }
        if seen.count > 0 {
            let middle = seen.sum / f32::from(seen.count);
            let count = usize::from(seen.count);
            places.insert(key, array::point_of(middle, regiment.facing, count));
        }
        if let Some(aim) = regiment.aim {
            aims.insert(key, aim);
        }
    }
    for (general, at) in &generals {
        let number = array::number_of(general.nth);
        places.insert((general.side, number), at.0);
    }

    let mut guards: [Vec<usize>; SIDES as usize] =
        std::array::from_fn(|_| vec![0; usize::from(array::generals())]);
    for (_, regiment, ..) in &regiments {
        if let Word::Guard(nth) = regiment.word {
            guards[usize::from(regiment.side)][usize::from(nth)] += 1;
        }
    }
    let mut guarded: [Vec<usize>; SIDES as usize] =
        std::array::from_fn(|_| vec![0; usize::from(array::generals())]);
    // Who is on each foe as of the last look: squads who come at one from one
    // way stand side by side, and on one spot they were one heap.
    let mut pressed: HashMap<(u8, u8), usize> = HashMap::default();
    for ((side, _), foe) in aims.iter() {
        *pressed.entry((*side, *foe)).or_default() += 1;
    }
    let mut pressing_side: [HashMap<u8, usize>; SIDES as usize] = Default::default();
    for (squad, mut regiment, leaderless, _) in &mut regiments {
        let Some(seen) = sighted.get(&squad).copied().filter(|seen| !seen.marching) else {
            continue;
        };
        let (side, number) = (regiment.side, regiment.squad);
        let pressing = &mut pressing_side[usize::from(side)];
        let other = 1 - side;
        let Some(here) = places.get(&(side, number)).copied() else {
            continue;
        };
        match regiment.word {
            Word::Attack(foe) if !places.contains_key(&(other, foe)) => {
                regiment.word = Word::Stand;
                regiment.anchor = here;
            }
            Word::Guard(nth) => {
                let (s, g) = (usize::from(side), usize::from(nth));
                match places.get(&(side, array::number_of(nth))) {
                    Some(general) => {
                        let (at, count) = (guarded[s][g], guards[s][g]);
                        regiment.anchor = array::guarding(*general, regiment.facing, at, count);
                        guarded[s][g] += 1;
                    }
                    None => {
                        regiment.word = Word::Stand;
                        regiment.anchor = here;
                    }
                }
            }
            _ => {}
        }
        let starts = outriders::starts(taking.as_deref(), side, number);
        let foes = places
            .iter()
            .filter(|((one, _), _)| *one == other && starts)
            .map(|((_, foe), there)| (*foe, *there));
        let aim = aim_of(&regiment, here, leaderless, foes, |foe| {
            running.contains(&(other, foe))
        });
        if regiment.aim.is_some() && aim.is_none() && !regiment.stance.comes_back() {
            regiment.anchor = here;
        }
        let (point, facing) = match aim.and_then(|foe| Some((foe, *places.get(&(other, foe))?))) {
            Some((foe, there)) => {
                let both = aims.get(&(other, foe)) == Some(&number);
                let (point, way) = array::meeting(here, there, both, regiment.facing);
                let nth = pressing.entry(foe).or_default();
                let count = pressed
                    .get(&(side, foe))
                    .copied()
                    .unwrap_or(0)
                    .max(*nth + 1);
                let pressed = array::pressing(there, point, way, *nth, count);
                *nth += 1;
                pressed
            }
            None => (regiment.anchor, regiment.facing),
        };
        if regiment.aim != aim {
            regiment.aim = aim;
        }
        let stirred = point.distance(regiment.point) > STIRS
            || facing.dot(regiment.facing) < TURNS
            || seen.ranks != regiment.ranks;
        if stirred {
            let point = array::open_near(point);
            regiment.point = point;
            regiment.facing = facing;
            regiment.ranks = seen.ranks;
            let ranks = seen.ranks;
            stands.insert(
                squad,
                Stands {
                    places: array::stands(point, facing),
                    ranks,
                },
            );
        }
    }
    for ((_, rank, _, mut posted, mut conduct, _), member) in &mut soldiers {
        if let Some(stands) = stands.get(&member.0) {
            let place = dealt(stands.ranks, rank.0);
            let spot = array::of_rank(&stands.places, place);
            send(&mut posted, spot);
            conduct.post = spot;
        }
    }
}

/// Stops each march told to go at what it meets while a foe is in docs/battledb's
/// sight of one of its squads, and that squad goes at the nearest. The rest
/// stand where they have got to, by their stance. With none of them at a foe
/// and none in sight, it goes on as it was told.
fn meet(
    mut banners: Query<(Entity, &mut Banner)>,
    mut regiments: Query<Commanded>,
    mut soldiers: Query<(&Soldier, &Position, &mut Conduct), Standing>,
    generals: Query<(&General, &Position), Up>,
    mut places: Local<HashMap<(u8, u8), (Vec2, usize)>>,
    taking: Option<Res<outriders::Taking>>,
) {
    if !banners.iter().any(|(_, banner)| banner.engages) {
        return;
    }
    places.clear();
    for (soldier, at, _) in &soldiers {
        let (sum, count) = places.entry((soldier.side, soldier.squad)).or_default();
        *sum += at.0;
        *count += 1;
    }
    for (_, (sum, count)) in places.iter_mut() {
        *sum /= *count as f32;
    }
    for (general, at) in &generals {
        places.insert((general.side, array::number_of(general.nth)), (at.0, 1));
    }
    let sight = array::sighting();
    let mut stopping: Vec<(u8, u8)> = Vec::new();
    for (_, mut banner) in &mut banners {
        if !banner.engages {
            continue;
        }
        let (side, other) = (banner.side, 1 - banner.side);
        let mut fighting = false;
        let mut stood: Vec<(u8, Vec2)> = Vec::new();
        for (mut regiment, _) in regiments.iter_mut() {
            if banner.leads(regiment.side, regiment.squad).is_none() {
                continue;
            }
            let Some((middle, count)) = places.get(&(side, regiment.squad)).copied() else {
                continue;
            };
            let here = array::point_of(middle, regiment.facing, count);
            let starts = outriders::starts(taking.as_deref(), side, regiment.squad);
            if let Word::Attack(foe) = regiment.word {
                let kept = starts
                    && places.get(&(other, foe)).is_some_and(|(there, _)| {
                        here.distance(*there) <= sight.reach + sight.slack
                    });
                if kept {
                    fighting = true;
                    continue;
                }
                regiment.word = Word::Stand;
            }
            let nearest = places
                .iter()
                .filter(|((one, _), (there, _))| {
                    starts && *one == other && here.distance(*there) <= sight.reach
                })
                .min_by(|((_, one), (at, _)), ((_, another), (there, _))| {
                    here.distance_squared(*at)
                        .total_cmp(&here.distance_squared(*there))
                        .then(one.cmp(another))
                })
                .map(|((_, foe), _)| *foe);
            match nearest {
                Some(foe) => {
                    regiment.word = Word::Attack(foe);
                    fighting = true;
                }
                None => stood.push((regiment.squad, here)),
            }
        }
        if fighting {
            for (mut regiment, _) in regiments.iter_mut() {
                let here = stood.iter().find(|(squad, _)| *squad == regiment.squad);
                if let Some((_, here)) = here.filter(|_| regiment.side == side) {
                    regiment.anchor = *here;
                }
            }
            stopping.extend(banner.squads.iter().map(|(squad, _)| (side, *squad)));
        }
        if fighting != banner.halted {
            banner.halted = fighting;
            if !fighting {
                banner.sent_from = Vec2::INFINITY;
                banner.waited = 0.0;
                let walks = banner.walks;
                banner.deal(walks, &mut regiments);
            }
        }
    }
    for (soldier, _, mut conduct) in &mut soldiers {
        if matches!(conduct.goal, Goal::March(_))
            && stopping.contains(&(soldier.side, soldier.squad))
        {
            conduct.goal = Goal::Idle;
        }
    }
}

/// Where an army stands, by the middle of its soldiers.
fn middle_of(soldiers: impl Iterator<Item = Vec2>) -> Option<Vec2> {
    let (sum, count) = soldiers.fold((Vec2::ZERO, 0.0), |(sum, count), at| {
        (sum + at, count + 1.0)
    });
    (count > 0.0).then(|| sum / count)
}

/// Runs every side nobody commands, by the orders a commander has: each squad
/// that can hear at the nearest foe not already crowded, and a general's last
/// squad back to them while a foe is near them.
/// Looks of the marshal an enemy squad gone out of its side's sight is still
/// gone for: about half a minute, so a rout that runs out of sight is run down
/// while the trail is fresh, and not left to rally.
const REMEMBERS_FOR: u8 = 4;

/// The marshal plays under the same fog as a commander: once a war's sight is
/// kept, it goes only for the enemy its own side has seen of late, and with
/// none it marches on where it last saw them, or on their line.
#[allow(clippy::too_many_arguments)]
fn marshal(
    commanders: Query<&Commander>,
    mut regiments: Query<(
        &mut Regiment,
        Has<Leaderless>,
        Option<&rareicon_world::heart::Heart>,
    )>,
    generals: Query<(&General, &Position), Up>,
    seen: Query<(&Soldier, &SeenBy)>,
    fog: Option<Res<SideRooms>>,
    taking: Option<Res<outriders::Taking>>,
    mut heard: Option<ResMut<outriders::Heard>>,
    mut last_seen: Local<[Option<Vec2>; SIDES as usize]>,
    mut known: Local<HashMap<(u8, u8), u8>>,
) {
    for looks in known.values_mut() {
        *looks += 1;
    }
    for (soldier, by) in &seen {
        for side in (0..SIDES).filter(|side| by.by(*side)) {
            known.insert((side, soldier.squad), 0);
        }
    }
    known.retain(|_, looks| *looks <= REMEMBERS_FOR);
    for side in 0..SIDES {
        if commanders.iter().any(|commander| commander.side == side) {
            continue;
        }
        let sees = |number: u8| fog.is_none() || known.contains_key(&(side, number));
        let broken = |heart: Option<&rareicon_world::heart::Heart>| {
            heart.is_some_and(|heart| heart.broken())
        };
        let mut foes: Vec<(u8, Vec2)> = regiments
            .iter()
            .filter(|(one, _, heart)| {
                one.side != side && one.standing > 0 && !broken(*heart) && sees(one.squad)
            })
            .map(|(one, ..)| (one.squad, one.point))
            .collect();
        let theirs = generals
            .iter()
            .filter(|(one, _)| one.side != side && sees(array::number_of(one.nth)));
        foes.extend(theirs.map(|(one, at)| (array::number_of(one.nth), at.0)));
        // A broken foe is run down only once nothing stands: chased first, it
        // drew whole squads across the field after one or two of the enemy.
        if foes.is_empty() {
            foes.extend(
                regiments
                    .iter()
                    .filter(|(one, ..)| one.side != side && one.standing > 0 && sees(one.squad))
                    .map(|(one, ..)| (one.squad, one.point)),
            );
        }
        let remembered = &mut last_seen[usize::from(side)];
        if let Some(told) = heard.as_deref_mut().and_then(|heard| heard.take(side)) {
            *remembered = Some(told);
        }
        if let Some(middle) = middle_of(foes.iter().map(|(_, at)| *at)) {
            *remembered = Some(middle);
        }
        if foes.is_empty() && fog.is_some() {
            seek(side, &mut regiments, remembered);
            continue;
        }
        let mut on: HashMap<u8, u8> = HashMap::default();
        for (one, ..) in &regiments {
            if let (true, Word::Attack(foe)) = (one.side == side, one.word) {
                *on.entry(foe).or_default() += 1;
            }
        }
        for (mut regiment, leaderless, _) in &mut regiments {
            if regiment.side != side || leaderless || regiment.standing == 0 {
                continue;
            }
            let nth = regiment.general;
            let general = generals
                .iter()
                .find(|(one, _)| **one == General { side, nth })
                .map(|(_, at)| at.0);
            let pressed = general.is_some_and(|at| {
                foes.iter()
                    .any(|(_, foe)| foe.distance(at) <= GUARDS_WITHIN)
            });
            if pressed && array::led_by(nth).last() == Some(regiment.squad) {
                regiment.word = Word::Guard(nth);
                continue;
            }
            if !outriders::starts(taking.as_deref(), side, regiment.squad) {
                if let Word::Attack(_) = regiment.word {
                    regiment.word = Word::Stand;
                    regiment.anchor = regiment.point;
                }
                continue;
            }
            if let Word::Attack(foe) = regiment.word
                && foes.iter().any(|(number, _)| *number == foe)
            {
                continue;
            }
            let here = regiment.point;
            let cost = |(number, at): &(u8, Vec2)| {
                let crowd = on.get(number).copied().unwrap_or(0);
                here.distance(*at) + f32::from(crowd) * CROWDED
            };
            let nearest = foes
                .iter()
                .min_by(|one, other| cost(one).total_cmp(&cost(other)).then(one.0.cmp(&other.0)));
            if let Some((foe, _)) = nearest {
                regiment.word = Word::Attack(*foe);
                *on.entry(*foe).or_default() += 1;
            }
        }
    }
}

/// Which side has lost, if one has: the first with no more than docs/battledb's
/// `yields` of its mustered soldiers left who stand and fight, the rest down or
/// with their squad broken and running.
fn loser(holding: [u16; SIDES as usize]) -> Option<u8> {
    let mustered = f32::from(array::squads()) * rareicon_world::squad::SCOUTS as f32;
    let yields = rareicon_world::heart::rule().yields * mustered;
    (0..SIDES).find(|side| f32::from(holding[usize::from(*side)]) <= yields)
}

/// Each side's soldiers on their feet, and of those the ones whose squad has
/// not broken, from each soldier's side and whether its squad is broken.
fn counted(
    soldiers: impl Iterator<Item = (u8, bool)>,
) -> ([u16; SIDES as usize], [u16; SIDES as usize]) {
    let mut up = [0_u16; SIDES as usize];
    let mut holding = [0_u16; SIDES as usize];
    for (side, broken) in soldiers {
        let side = usize::from(side);
        if side < up.len() {
            up[side] += 1;
            holding[side] += u16::from(!broken);
        }
    }
    (up, holding)
}

/// A side's eyes on their feet, each with how far it sees, by bucket.
type Eyes = HashMap<IVec2, Vec<(Vec2, f32)>>;

/// A war's body as sight weighs it.
type Watched = (
    Entity,
    &'static Soldier,
    &'static Position,
    Option<&'static SeenBy>,
    Has<Fallen>,
    Has<Downed>,
);

/// Marks which sides see each of a war's bodies: within docs/battledb's
/// `sight.reach` of one of theirs on its feet, or an outrider's own, less after dark and less again
/// for one in a wood, and kept until `slack` past it.
/// The eyes are bucketed a reach wide, so a body asks only the nine buckets
/// round it.
fn spot(
    bodies: Query<Watched>,
    hours: Option<Res<crate::hours::Hours>>,
    sky: Option<Res<mmorpg_net::dim2::Sky>>,
    mut eyes: Local<[Eyes; SIDES as usize]>,
    mut commands: Commands,
) {
    let sight = array::sighting();
    let now = crate::combat::now_of(hours.as_deref());
    let weather = mmorpg_net::dim2::Sky::over(sky.as_deref(), now);
    let dusk = rareicon_world::rule::sight_share(now.clock())
        * rareicon_world::weather::sight_share_at(weather, now);
    let wide = array::furthest_reach() + sight.slack;
    let bucket = |at: Vec2| (at / wide).floor().as_ivec2();
    for side in eyes.iter_mut() {
        side.values_mut().for_each(Vec::clear);
    }
    for (_, soldier, at, _, fallen, downed) in &bodies {
        if !fallen
            && !downed
            && let Some(side) = eyes.get_mut(usize::from(soldier.side))
        {
            let reach = array::reach_of(soldier.squad) * dusk;
            side.entry(bucket(at.0)).or_default().push((at.0, reach));
        }
    }
    for (body, soldier, at, seen, ..) in &bodies {
        let was = seen.copied().unwrap_or_default();
        let cover = rareicon_world::rule::cover_share(at.0);
        let mut now = 0_u8;
        for (side, eyes) in (0..SIDES).zip(eyes.iter()) {
            if side == soldier.side {
                continue;
            }
            let slack = match was.by(side) {
                true => sight.slack,
                false => 0.0,
            };
            let here = bucket(at.0);
            let sees = (-1..=1)
                .flat_map(|y| (-1..=1).map(move |x| here + IVec2::new(x, y)))
                .filter_map(|near| eyes.get(&near))
                .flatten()
                .any(|(eye, reach)| {
                    let reach = reach * cover + slack;
                    eye.distance_squared(at.0) <= reach * reach
                });
            now |= u8::from(sees) << side;
        }
        if seen.is_none() || was.0 != now {
            commands.entity(body).insert(SeenBy(now));
        }
    }
}

/// Sends `side`'s squads that nobody leads on, in a line, toward where the
/// enemy was last seen, or toward their line with nothing seen yet. Arrived
/// with still nothing in sight, the memory is let go, so the next look goes for
/// their line.
fn seek(
    side: u8,
    regiments: &mut Query<(
        &mut Regiment,
        Has<Leaderless>,
        Option<&rareicon_world::heart::Heart>,
    )>,
    remembered: &mut Option<Vec2>,
) {
    let to = remembered.unwrap_or_else(|| front_of(field(), 1 - side));
    let ours = regiments
        .iter()
        .filter(|(one, leaderless, _)| one.side == side && !leaderless && one.standing > 0);
    if middle_of(ours.map(|(one, ..)| one.point)).is_some_and(|middle| middle.distance(to) < FRONT)
    {
        *remembered = None;
    }
    let facing = array::faces(side);
    let tile = rareicon_world::TILE_SIZE as f32;
    for (mut regiment, leaderless, _) in regiments.iter_mut() {
        if regiment.side != side || leaderless || regiment.standing == 0 {
            continue;
        }
        if matches!(regiment.word, Word::Guard(_)) {
            continue;
        }
        let point = array::point(
            array::Shape::Line,
            to,
            facing,
            usize::from(regiment.squad),
            usize::from(array::squads()),
        );
        regiment.word = Word::Stand;
        if regiment.anchor.distance(point) > tile {
            regiment.anchor = point;
            regiment.facing = facing;
        }
    }
}

fn outcome(side: u8, lost: Option<u8>) -> Option<bool> {
    lost.map(|lost| lost != side)
}

fn tally(
    soldiers: Query<(&Soldier, Option<&crate::band::InBand>), Standing>,
    hearts: Query<&rareicon_world::heart::Heart>,
    mut lost: Local<Option<u8>>,
    mut links: Query<(&Commander, &mut MessageSender<WarTally>)>,
) {
    let (up, holding) = counted(soldiers.iter().map(|(soldier, band)| {
        let broken = band
            .and_then(|band| hearts.get(band.0).ok())
            .is_some_and(|heart| heart.broken());
        (soldier.side, broken)
    }));
    // Once it is over it stays over: a broken army that rallies afterwards
    // does not take a won war back.
    if lost.is_none() {
        *lost = loser(holding);
    }
    for (commander, mut sender) in &mut links {
        let side = usize::from(commander.side).min(up.len() - 1);
        let ours = up[side];
        let theirs = up.iter().sum::<u16>() - ours;
        sender.send::<GameChannel>(WarTally {
            side: commander.side,
            ours,
            theirs,
            won: outcome(commander.side, *lost),
        });
    }
}

/// A general as the roll tells of them.
type Called = (
    &'static General,
    &'static Position,
    &'static PlayerName,
    Has<Fallen>,
    Has<Downed>,
);

/// What `regiment` is about, by the banner it marches under or by its word.
fn doing(regiment: &Regiment, under: Option<&Banner>) -> SquadDoing {
    if let Some(foe) = under.and_then(|banner| banner.foe) {
        return SquadDoing::Attack(foe);
    }
    let on = under.map(|banner| banner.round.as_ref().map(beats::Round::kind));
    match (on, regiment.word) {
        (Some(Some(kind)), _) => SquadDoing::Beat(kind),
        (Some(None), _) => SquadDoing::March,
        (None, Word::Stand) => SquadDoing::Stand,
        (None, Word::Hold) => SquadDoing::Hold,
        (None, Word::Attack(number)) => SquadDoing::Attack(number),
        (None, Word::Guard(nth)) => SquadDoing::Guard(nth),
    }
}

/// Where `side`'s own generals and squads stand, and nobody else's.
fn roll_of(
    side: u8,
    generals: &Query<Called>,
    regiments: &Query<(&Regiment, Option<&rareicon_world::heart::Heart>)>,
    banners: &Query<&Banner>,
    outposts: &Query<&outposts::Outpost>,
) -> WarRoll {
    let mut told: Vec<GeneralRoll> = generals
        .iter()
        .filter(|(general, ..)| general.side == side)
        .map(|(general, at, name, fallen, downed)| GeneralRoll {
            nth: general.nth,
            at: at.0,
            up: !fallen && !downed,
            name: name.0.clone(),
        })
        .collect();
    told.sort_by_key(|general| general.nth);
    let mut squads: Vec<SquadRoll> = regiments
        .iter()
        .filter(|(regiment, _)| regiment.side == side)
        .map(|(regiment, heart)| SquadRoll {
            squad: regiment.squad,
            at: regiment.point,
            standing: regiment.standing,
            stance: regiment.stance,
            broken: heart.is_some_and(|heart| heart.broken()),
            doing: doing(
                regiment,
                banners
                    .iter()
                    .find(|banner| banner.leads(regiment.side, regiment.squad).is_some()),
            ),
            road: banners
                .iter()
                .find_map(|banner| banner.road(regiment.side, regiment.squad))
                .unwrap_or_default(),
        })
        .collect();
    squads.sort_by_key(|squad| squad.squad);
    let mut held: Vec<OutpostRoll> = outposts.iter().map(|one| one.roll()).collect();
    held.sort_by_key(|one| one.nth);
    WarRoll {
        field: field(),
        generals: told,
        squads,
        outposts: held,
    }
}

/// Tells each commander where their own generals and squads stand.
fn roll(
    generals: Query<Called>,
    regiments: Query<(&Regiment, Option<&rareicon_world::heart::Heart>)>,
    banners: Query<&Banner>,
    outposts: Query<&outposts::Outpost>,
    mut links: Query<(&Commander, &mut MessageSender<WarRoll>)>,
) {
    for (commander, mut sender) in &mut links {
        let roll = roll_of(commander.side, &generals, &regiments, &banners, &outposts);
        sender.send::<GameChannel>(roll);
    }
}

pub struct WarPlugin;

impl Plugin for WarPlugin {
    fn build(&self, app: &mut App) {
        let at_war = resource_exists::<WarMatch>;
        app.init_resource::<Held>();
        app.init_resource::<Vacated>().add_observer(vacate);
        app.init_resource::<outriders::Taking>().add_systems(
            FixedUpdate,
            outriders::weigh
                .before(crate::navigate::NavSet::Decide)
                .run_if(resource_exists::<Mustered>),
        );
        app.init_resource::<outriders::Heard>();
        app.add_message::<outriders::Reported>().add_systems(
            Update,
            (
                enlist.run_if(at_war),
                // `squads()` before the watch is laid lays it out on the tick:
                // seconds, and a client on netcode's default timeout is lost.
                muster.run_if(
                    at_war
                        .and_then(not(resource_exists::<Mustered>))
                        .and_then(|| rareicon_world::warm::WATCH.done()),
                ),
                (restand, seat).chain().run_if(resource_exists::<Mustered>),
                (march, orders, beats::heard, advance)
                    .chain()
                    .run_if(at_war),
                marshal.run_if(resource_exists::<Mustered>.and_then(on_timer(MARSHAL_EVERY))),
                (rally, meet, engage, stand_generals, outposts::hold)
                    .chain()
                    .run_if(resource_exists::<Mustered>.and_then(on_timer(LOOK_EVERY))),
                outriders::mount.run_if(resource_exists::<Mustered>),
                (
                    spot,
                    outriders::reports,
                    outriders::tell,
                    outriders::turn_back,
                )
                    .chain()
                    .run_if(resource_exists::<Mustered>.and_then(on_timer(SPOT_EVERY))),
                borders::watch.run_if(at_war.and_then(on_timer(Duration::from_secs_f32(
                    rareicon_world::beat::beating().looks,
                )))),
                (tally, roll)
                    .chain()
                    .run_if(resource_exists::<Mustered>.and_then(on_timer(TALLY_EVERY))),
            )
                .chain(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band::InBand;
    use crate::conduct::muster::Muster;
    use crate::conduct::{Menaces, act, blows, decide, menaces};
    use crate::navigate::NavSet;
    use bevy::ecs::system::RunSystemOnce;
    use mmorpg_net::dim2::{Beast, Storey, Velocity};
    use rareicon_world::chunk::world_to_tile;
    use rareicon_world::sheet::GUARD_REACH;

    pub(super) fn soldier(world: &mut World, side: u8, squad: u8, at: Vec2) -> Entity {
        let led = world.spawn_empty().id();
        let mut row = rareicon_world::squad::squads()[0].clone();
        row.post.at = at;
        world
            .spawn((
                Soldier { side, squad },
                Rank(0),
                Posted(row),
                Conduct::fighter(
                    Style::Close,
                    128.0,
                    at,
                    SquadStance::Aggressive.drill().leash,
                ),
                MemberOf(led),
                Position(at),
            ))
            .id()
    }

    /// A plain march, in a line, in place of whatever was under way.
    pub(super) fn march() -> March {
        March {
            squads: Vec::new(),
            to: Vec2::ZERO,
            queued: false,
            shape: array::Shape::Line,
            facing: None,
            engages: false,
            foe: None,
        }
    }

    pub(super) fn post(world: &World, who: Entity) -> Vec2 {
        world.get::<Posted>(who).unwrap().0.post.at
    }

    fn ordered(world: &mut World, order: March, commander: Option<Commander>) {
        set_off(world, order, commander);
        let past = array::marching().waits + 1.0;
        for _ in 0..64 {
            let mut banners = world.query::<&Banner>();
            if banners.iter(world).next().is_none() {
                return;
            }
            walk_banners(world, past);
        }
        panic!("a march never arrived");
    }

    /// `order` given, its march only raised and not yet walked.
    pub(super) fn set_off(world: &mut World, order: March, commander: Option<Commander>) {
        world
            .run_system_once(
                move |mut soldiers: Query<Ranks>,
                      mut regiments: Query<Commanded>,
                      mut banners: Query<(Entity, &mut Banner)>,
                      mut commands: Commands| {
                    obey(
                        &order,
                        commander.as_ref(),
                        &mut soldiers,
                        &mut regiments,
                        &mut banners,
                        &mut commands,
                        None,
                    );
                },
            )
            .unwrap();
    }

    /// Every march walked on by `seconds`, and what its commanders were told
    /// of stops lost.
    pub(super) fn walk_banners(world: &mut World, seconds: f32) -> Vec<(u8, StopLost)> {
        world
            .run_system_once(
                move |mut banners: Query<(Entity, &mut Banner)>,
                      mut soldiers: Query<Ranks>,
                      army: Query<(Entity, &Soldier, Has<Fallen>)>,
                      mut regiments: Query<Commanded>,
                      outposts: Query<&outposts::Outpost>,
                      mut commands: Commands| {
                    let mut told = Vec::new();
                    advance_banners(
                        seconds,
                        &mut banners,
                        &mut soldiers,
                        &army,
                        &mut regiments,
                        &beats::holders(outposts.iter()),
                        &mut told,
                        &mut commands,
                    );
                    told
                },
            )
            .unwrap()
    }

    pub(super) fn regiment(world: &mut World, side: u8, squad: u8, anchor: Vec2) -> Entity {
        world
            .spawn(Regiment::raised(side, squad, anchor, array::faces(side)))
            .id()
    }

    /// A soldier of `squad` of `side`, under a regiment, standing as a war's do.
    pub(super) fn enrolled(world: &mut World, led: Entity, rank: u8, at: Vec2) -> Entity {
        let regiment = *world.get::<Regiment>(led).unwrap();
        let body = soldier(world, regiment.side, regiment.squad, at);
        let mut conduct = *world.get::<Conduct>(body).unwrap();
        drill(&mut conduct, SquadStance::default());
        world
            .entity_mut(body)
            .insert((MemberOf(led), Rank(rank), conduct));
        body
    }

    fn said(world: &mut World, order: WarOrder, side: u8) {
        world
            .run_system_once(
                move |mut soldiers: Query<Ranks>,
                      mut regiments: Query<Commanded>,
                      generals: Query<&General, Up>,
                      mut banners: Query<(Entity, &mut Banner)>,
                      mut commands: Commands| {
                    let Some(order) = word_heard(order.clone()) else {
                        return;
                    };
                    carry(
                        &order,
                        side,
                        &mut soldiers,
                        &mut regiments,
                        &generals,
                        &mut banners,
                        &mut commands,
                    );
                },
            )
            .unwrap();
    }

    pub(super) fn word(world: &World, led: Entity) -> Word {
        world.get::<Regiment>(led).unwrap().word
    }

    fn look(world: &mut World) {
        world.run_system_once(engage).unwrap();
        world.flush();
    }

    /// Two squads a side's width apart, each of one soldier, and a general up
    /// for each so nobody is leaderless.
    fn two_squads(apart: f32) -> (World, Entity, Entity) {
        let mut world = World::new();
        let middle = field();
        let (west, east) = (
            middle - Vec2::X * apart / 2.0,
            middle + Vec2::X * apart / 2.0,
        );
        let ours = regiment(&mut world, 0, 0, west);
        let theirs = regiment(&mut world, 1, 0, east);
        enrolled(&mut world, ours, 0, west);
        enrolled(&mut world, theirs, 0, east);
        general_body(&mut world, 0, 0, west - Vec2::X * 64.0);
        general_body(&mut world, 1, 0, east + Vec2::X * 64.0);
        (world, ours, theirs)
    }

    #[test]
    fn an_order_to_attack_sends_a_squad_at_its_target_however_far() {
        let (mut world, ours, theirs) = two_squads(1000.0);
        let order = WarOrder {
            squads: vec![0],
            word: WarWord::Attack(0),
        };
        said(&mut world, order, 0);
        assert_eq!(word(&world, ours), Word::Attack(0));
        look(&mut world);
        let regiment = world.get::<Regiment>(ours).unwrap();
        assert_eq!(regiment.aim, Some(0));
        let target = world.get::<Regiment>(theirs).unwrap().anchor;
        assert!((regiment.point.distance(target) - array::MEET).abs() < 16.0);
    }

    #[test]
    fn a_squad_attacks_a_general_by_their_number() {
        let (mut world, ours, _) = two_squads(1000.0);
        let order = WarOrder {
            squads: vec![0],
            word: WarWord::Attack(array::number_of(0)),
        };
        said(&mut world, order, 0);
        look(&mut world);
        let regiment = world.get::<Regiment>(ours).unwrap();
        assert_eq!(regiment.aim, Some(array::number_of(0)));
    }

    #[test]
    fn a_squad_whose_target_is_gone_stands_where_it_is() {
        let (mut world, ours, _) = two_squads(1000.0);
        let order = WarOrder {
            squads: vec![0],
            word: WarWord::Attack(4),
        };
        said(&mut world, order, 0);
        look(&mut world);
        let regiment = world.get::<Regiment>(ours).unwrap();
        assert_eq!(regiment.word, Word::Stand);
        assert_eq!(regiment.aim, None);
    }

    #[test]
    fn a_word_for_nobody_there_is_refused() {
        let attack = |number| WarOrder {
            squads: vec![0],
            word: WarWord::Attack(number),
        };
        assert!(word_heard(attack(array::number_of(array::generals() - 1))).is_some());
        assert!(word_heard(attack(array::number_of(array::generals()))).is_none());
        let guard = WarOrder {
            squads: vec![0],
            word: WarWord::Guard(array::generals()),
        };
        assert!(word_heard(guard).is_none());
        let named = WarOrder {
            squads: vec![4, 200, 4, array::squads()],
            word: WarWord::Hold,
        };
        assert_eq!(word_heard(named).unwrap().squads, vec![4]);
    }

    #[test]
    fn a_leaderless_squad_hears_no_word_and_an_enemy_s_none_of_ours() {
        let (mut world, ours, theirs) = two_squads(1000.0);
        world.entity_mut(ours).insert(Leaderless);
        let hold = WarOrder {
            squads: vec![0],
            word: WarWord::Hold,
        };
        said(&mut world, hold, 0);
        assert_eq!(word(&world, ours), Word::Stand);
        assert_eq!(word(&world, theirs), Word::Stand);
    }

    #[test]
    fn a_squad_told_to_hold_goes_for_nothing_near_it() {
        let (mut world, ours, _) = two_squads(100.0);
        let hold = WarOrder {
            squads: vec![0],
            word: WarWord::Hold,
        };
        said(&mut world, hold, 0);
        let was = world.get::<Regiment>(ours).unwrap().anchor;
        look(&mut world);
        let regiment = world.get::<Regiment>(ours).unwrap();
        assert_eq!(regiment.aim, None);
        assert_eq!(regiment.point, was);
    }

    #[test]
    fn an_order_to_hold_stops_a_march_where_it_has_got_to() {
        let (mut world, ours, _) = two_squads(1000.0);
        let body = enrolled(&mut world, ours, 1, field());
        world.get_mut::<Conduct>(body).unwrap().march(field());
        let hold = WarOrder {
            squads: vec![0],
            word: WarWord::Hold,
        };
        said(&mut world, hold, 0);
        assert_eq!(world.get::<Conduct>(body).unwrap().goal, Goal::Idle);
    }

    #[test]
    fn a_soldier_lifted_after_its_squad_marched_on_rejoins_it_in_its_place() {
        let here = field();
        let mut world = World::new();
        let led = regiment(&mut world, 0, 1, here);
        let fell = enrolled(&mut world, led, 0, here);
        let stood = enrolled(&mut world, led, 1, here + Vec2::Y * 20.0);
        world
            .entity_mut(fell)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        let order = March {
            squads: vec![1],
            to: here + Vec2::X * 600.0,
            ..march()
        };
        ordered(&mut world, order, Some(Commander { side: 0 }));
        for body in [fell, stood] {
            let at = post(&world, body);
            world.get_mut::<Position>(body).unwrap().0 = at;
            world.get_mut::<Conduct>(body).unwrap().goal = Goal::Idle;
        }
        look(&mut world);
        assert_eq!(world.get::<Regiment>(led).unwrap().ranks, 0b10);

        world.entity_mut(fell).remove::<Downed>();
        look(&mut world);
        let regiment = *world.get::<Regiment>(led).unwrap();
        assert_eq!(regiment.ranks, 0b11, "the risen rank was not dealt back in");
        for (body, rank) in [(fell, 0), (stood, 1)] {
            let place = dealt(regiment.ranks, rank);
            let spot = array::stand(regiment.point, regiment.facing, place);
            assert_eq!(post(&world, body), spot, "rank {rank} kept a stale place");
        }
        assert_ne!(post(&world, fell), post(&world, stood), "two on one place");
    }

    #[test]
    fn a_stance_changes_how_a_squad_fights_and_leaves_its_march_alone() {
        let (mut world, ours, _) = two_squads(1000.0);
        let body = enrolled(&mut world, ours, 1, field());
        world.get_mut::<Conduct>(body).unwrap().march(field());
        let order = WarOrder {
            squads: vec![0],
            word: WarWord::Stance(SquadStance::Defensive),
        };
        said(&mut world, order, 0);
        assert_eq!(
            world.get::<Regiment>(ours).unwrap().stance,
            SquadStance::Defensive
        );
        let conduct = world.get::<Conduct>(body).unwrap();
        assert!(!conduct.can.contains(Can::TEND));
        assert!(matches!(conduct.goal, Goal::March(_)));
    }

    #[test]
    fn an_aggressive_squad_runs_down_a_broken_foe_past_its_leash() {
        let anchor = Vec2::ZERO;
        let leash = SquadStance::Aggressive.drill().leash;
        let here = Vec2::new(leash, 0.0);
        let fled = [(3, Vec2::new(leash * 1.5, 0.0))].into_iter();
        let mut regiment = Regiment::raised(0, 0, anchor, Vec2::X);
        regiment.aim = Some(3);
        assert_eq!(
            aim_of(&regiment, here, false, fled.clone(), |_| false),
            None
        );
        assert_eq!(
            aim_of(&regiment, here, false, fled.clone(), |foe| foe == 3),
            Some(3)
        );
        regiment.stance = SquadStance::Guarding;
        assert_eq!(
            aim_of(&regiment, here, false, fled, |foe| foe == 3),
            None,
            "a guard left its post for a rout"
        );
    }

    #[test]
    fn stances_take_up_what_comes_near_as_far_as_each_goes() {
        let here = Vec2::ZERO;
        let foes = |at: f32| [(3, Vec2::new(at, 0.0))].into_iter();
        let mut regiment = Regiment::raised(0, 0, here, Vec2::X);
        assert_eq!(
            aim_of(&regiment, here, false, foes(200.0), |_| false),
            Some(3)
        );
        assert_eq!(aim_of(&regiment, here, false, foes(400.0), |_| false), None);
        regiment.stance = SquadStance::Guarding;
        assert_eq!(
            aim_of(&regiment, here, false, foes(100.0), |_| false),
            Some(3)
        );
        assert_eq!(aim_of(&regiment, here, false, foes(200.0), |_| false), None);
        regiment.stance = SquadStance::Defensive;
        assert_eq!(aim_of(&regiment, here, false, foes(1.0), |_| false), None);
    }

    #[test]
    fn a_guarding_squad_comes_back_and_an_aggressive_one_stands_where_it_won() {
        for (stance, stays) in [
            (SquadStance::Aggressive, true),
            (SquadStance::Guarding, false),
        ] {
            let (mut world, ours, _) = two_squads(100.0);
            world.get_mut::<Regiment>(ours).unwrap().stance = stance;
            look(&mut world);
            assert_eq!(world.get::<Regiment>(ours).unwrap().aim, Some(0));
            let was = world.get::<Regiment>(ours).unwrap().anchor;

            let all: Vec<(Entity, u8)> = world
                .query::<(Entity, &Soldier)>()
                .iter(&world)
                .map(|(who, soldier)| (who, soldier.side))
                .collect();
            for (who, side) in all {
                match side {
                    0 => world.get_mut::<Position>(who).unwrap().0.x += 60.0,
                    _ => {
                        world.despawn(who);
                    }
                }
            }
            look(&mut world);
            let regiment = world.get::<Regiment>(ours).unwrap();
            assert_eq!(regiment.aim, None);
            assert_eq!(regiment.anchor != was, stays, "{stance:?}");
        }
    }

    #[test]
    fn a_leaderless_squad_looking_for_a_fight_finds_one_anywhere() {
        let here = Vec2::ZERO;
        let far = [(1, Vec2::new(9000.0, 0.0))].into_iter();
        let mut regiment = Regiment::raised(0, 0, here, Vec2::X);
        assert_eq!(aim_of(&regiment, here, false, far.clone(), |_| false), None);
        assert_eq!(
            aim_of(&regiment, here, true, far.clone(), |_| false),
            Some(1)
        );
        regiment.stance = SquadStance::Defensive;
        assert_eq!(aim_of(&regiment, here, true, far, |_| false), None);
    }

    #[test]
    fn a_squad_guarding_a_general_stays_by_them_and_a_dead_one_lets_it_go() {
        let (mut world, ours, _) = two_squads(1000.0);
        let wren = general_body(&mut world, 0, 1, field() - Vec2::Y * 300.0);
        let guard = WarOrder {
            squads: vec![0],
            word: WarWord::Guard(1),
        };
        said(&mut world, guard, 0);
        look(&mut world);
        let anchor = world.get::<Regiment>(ours).unwrap().anchor;
        let at = world.get::<Position>(wren).unwrap().0;
        assert!(anchor.distance(at) < 100.0);

        world.entity_mut(wren).insert(Fallen::now());
        look(&mut world);
        assert_eq!(word(&world, ours), Word::Stand);
    }

    #[test]
    fn a_general_who_is_down_cannot_be_guarded() {
        let (mut world, ours, _) = two_squads(1000.0);
        let wren = general_body(&mut world, 0, 1, field());
        world.entity_mut(wren).insert(Fallen::now());
        let guard = WarOrder {
            squads: vec![0],
            word: WarWord::Guard(1),
        };
        said(&mut world, guard, 0);
        assert_eq!(word(&world, ours), Word::Stand);
    }

    #[test]
    fn a_squad_on_the_march_is_left_to_it() {
        let (mut world, ours, _) = two_squads(100.0);
        let bodies: Vec<Entity> = world
            .query_filtered::<Entity, With<Rank>>()
            .iter(&world)
            .collect();
        for body in bodies {
            if let Some(mut conduct) = world.get_mut::<Conduct>(body) {
                conduct.march(field());
            }
        }
        look(&mut world);
        assert_eq!(world.get::<Regiment>(ours).unwrap().aim, None);
    }

    pub(super) fn general_body(world: &mut World, side: u8, nth: u8, at: Vec2) -> Entity {
        let body = soldier(world, side, array::number_of(nth), at);
        world
            .entity_mut(body)
            .insert(General { side, nth })
            .remove::<MemberOf>();
        body
    }

    #[test]
    fn a_side_s_roll_tells_of_its_own_and_never_of_the_other_side() {
        let mut world = World::new();
        for side in 0..SIDES {
            let name = PlayerName(format!("general of {side}"));
            let general = general_body(&mut world, side, 0, Vec2::ZERO);
            world.entity_mut(general).insert(name);
            regiment(&mut world, side, side + 1, Vec2::ZERO);
        }
        let rolls = world
            .run_system_once(
                |generals: Query<Called>,
                 regiments: Query<(&Regiment, Option<&rareicon_world::heart::Heart>)>,
                 banners: Query<&Banner>,
                 outposts: Query<&outposts::Outpost>| {
                    [0, 1].map(|side| roll_of(side, &generals, &regiments, &banners, &outposts))
                },
            )
            .unwrap();
        for (side, roll) in (0..SIDES).zip(rolls) {
            let squads: Vec<u8> = roll.squads.iter().map(|squad| squad.squad).collect();
            assert_eq!(squads, vec![side + 1], "side {side} was told of {squads:?}");
            let generals: Vec<&str> = roll.generals.iter().map(|one| one.name.as_str()).collect();
            assert_eq!(generals, vec![format!("general of {side}")]);
        }
    }

    #[test]
    fn a_broken_squad_s_roll_says_so() {
        use rareicon_world::heart::Heart;
        let mut world = World::new();
        regiment(&mut world, 0, 1, Vec2::ZERO);
        let running = regiment(&mut world, 0, 2, Vec2::ZERO);
        regiment(&mut world, 0, 3, Vec2::ZERO);
        world.entity_mut(running).insert(Heart::default());
        let tell = |world: &mut World| {
            world
                .run_system_once(
                    |generals: Query<Called>,
                     regiments: Query<(&Regiment, Option<&Heart>)>,
                     banners: Query<&Banner>,
                     outposts: Query<&outposts::Outpost>| {
                        roll_of(0, &generals, &regiments, &banners, &outposts)
                            .squads
                            .iter()
                            .map(|squad| (squad.squad, squad.broken))
                            .collect::<Vec<_>>()
                    },
                )
                .unwrap()
        };
        assert_eq!(tell(&mut world), vec![(1, false), (2, false), (3, false)]);
        let mut heart = world.get_mut::<Heart>(running).unwrap();
        while !heart.broken() {
            heart.struck_behind();
        }
        assert_eq!(
            tell(&mut world),
            vec![(1, false), (2, true), (3, false)],
            "a rout was told of as standing"
        );
    }

    #[test]
    fn a_squad_whose_general_is_down_is_leaderless_until_they_are_up() {
        let mut world = World::new();
        let wren = general_body(&mut world, 0, 1, Vec2::ZERO);
        general_body(&mut world, 0, 2, Vec2::ZERO);
        let led = regiment(&mut world, 0, 2, Vec2::ZERO);
        let other = regiment(&mut world, 0, 4, Vec2::ZERO);
        let foes = regiment(&mut world, 1, 2, Vec2::ZERO);
        world.run_system_once(rally).unwrap();
        assert!(world.get::<Leaderless>(led).is_none());
        assert!(world.get::<Leaderless>(other).is_none());
        assert!(
            world.get::<Leaderless>(foes).is_some(),
            "a side with nobody"
        );

        world
            .entity_mut(wren)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        world.run_system_once(rally).unwrap();
        assert!(world.get::<Leaderless>(led).is_some());
        assert!(world.get::<Leaderless>(other).is_none());

        world.entity_mut(wren).remove::<Downed>();
        world.run_system_once(rally).unwrap();
        assert!(world.get::<Leaderless>(led).is_none());
    }

    #[test]
    fn a_leaderless_squad_hears_no_march_and_the_rest_of_an_order_stands() {
        let mine = Commander { side: 0 };
        let here = Vec2::new(-100.0, 0.0);
        let to = Vec2::new(900.0, 900.0);
        let mut world = World::new();
        let deaf_one = soldier(&mut world, 0, 0, here);
        let other = soldier(&mut world, 0, 4, here);
        let lost = regiment(&mut world, 0, 0, here);
        world.entity_mut(lost).insert(Leaderless);
        regiment(&mut world, 0, 4, here);
        let order = March {
            squads: vec![0, 4],
            to,
            ..march()
        };
        ordered(&mut world, order, Some(mine));
        assert_eq!(post(&world, deaf_one), here);
        assert_eq!(post(&world, other), to, "one squad's line is its own");
        assert_eq!(world.get::<Regiment>(lost).unwrap().anchor, here);
    }

    #[test]
    fn a_general_with_nothing_left_to_lead_stands_where_they_are() {
        let at = field();
        let mut world = World::new();
        let wren = general_body(&mut world, 0, 1, at);
        let wiped = regiment(&mut world, 0, 2, at + Vec2::new(900.0, 0.0));
        world.get_mut::<Regiment>(wiped).unwrap().standing = 0;
        world.run_system_once(stand_generals).unwrap();
        assert_eq!(post(&world, wren), at);
    }

    #[test]
    fn a_leaderless_squad_fights_on() {
        let mut app = battle();
        let here = field();
        let (ours, theirs) = engaged(&mut app, here);
        let lost = regiment(app.world_mut(), 0, 0, here);
        app.world_mut().entity_mut(lost).insert(Leaderless);
        order(&mut app, 0, 0, here + Vec2::new(-200.0, 0.0));
        tick(&mut app, 30);
        assert_eq!(goal(&app, ours), Goal::Fight(theirs));
        let struck = app.world().get::<Health>(theirs).unwrap();
        assert!(struck.current < struck.max, "it stopped striking");
    }

    fn defends(app: &mut App, who: Entity) {
        drill(
            &mut app.world_mut().get_mut::<Conduct>(who).unwrap(),
            SquadStance::Defensive,
        );
    }

    #[test]
    fn a_defensive_soldier_strikes_a_foe_at_arms_reach() {
        let mut app = battle();
        let here = field();
        let ours = fighter(&mut app, 0, 0, here);
        defends(&mut app, ours);
        let theirs = fighter(&mut app, 1, 0, here + Vec2::new(16.0, 0.0));
        defends(&mut app, theirs);
        tick(&mut app, 60);
        assert_eq!(goal(&app, ours), Goal::Fight(theirs));
        let struck = app.world().get::<Health>(theirs).unwrap();
        assert!(struck.current < struck.max, "it stood and was struck");
        assert!(
            at(&app, ours).distance(here) < GUARD_REACH,
            "it left its place"
        );
    }

    #[test]
    fn a_held_soldier_lets_a_foe_three_tiles_off_be() {
        let off = Vec2::new(rareicon_world::TILE_SIZE as f32 * 3.0, 0.0);
        for held in [false, true] {
            let mut app = battle();
            let here = field();
            let ours = fighter(&mut app, 0, 0, here);
            if held {
                defends(&mut app, ours);
            }
            let foe = bystander(&mut app, here + off);
            tick(&mut app, 60);
            match held {
                true => {
                    assert_eq!(goal(&app, ours), Goal::Idle, "it went for the foe");
                    assert!(at(&app, ours).distance(here) < 1.0, "it left its place");
                }
                false => assert_eq!(goal(&app, ours), Goal::Fight(foe), "nothing was near"),
            }
        }
    }

    #[test]
    fn a_held_soldier_in_a_fight_marches_when_told() {
        let mut app = battle();
        let here = field();
        let (ours, theirs) = engaged(&mut app, here);
        defends(&mut app, ours);
        defends(&mut app, theirs);
        tick(&mut app, 3);
        assert_eq!(goal(&app, ours), Goal::Fight(theirs));
        let to = here + Vec2::new(-200.0, 60.0);
        order(&mut app, 0, 0, to);
        let Goal::March(spot) = goal(&app, ours) else {
            panic!("it held its fight");
        };
        walk_out(&mut app, ours);
        assert!(at(&app, ours).distance(spot) <= GUARD_REACH * 2.0);
    }

    #[test]
    fn a_defensive_caster_still_casts() {
        use rareicon_world::items::{Garb, Slot, WAND, WOODEN, Wardrobe};
        let mut app = battle();
        let here = field();
        let ours = fighter(&mut app, 0, 0, here);
        app.world_mut().entity_mut(ours).insert((
            mmorpg_net::dim2::Wearing(Wardrobe::of(vec![Garb::new(Slot::Sword, WAND, WOODEN)])),
            mmorpg_net::Mana {
                current: 1000,
                max: 1000,
            },
        ));
        app.world_mut().get_mut::<Conduct>(ours).unwrap().style = Style::Cast;
        defends(&mut app, ours);
        let theirs = fighter(&mut app, 1, 0, here + Vec2::new(100.0, 0.0));
        defends(&mut app, theirs);
        tick(&mut app, 60);
        assert_eq!(goal(&app, ours), Goal::Fight(theirs));
        assert!(
            app.world().get::<mmorpg_net::Mana>(ours).unwrap().current < 1000,
            "it never cast"
        );
    }

    #[test]
    fn the_marshal_sends_a_side_nobody_commands_at_the_nearest_foe() {
        let mut world = World::new();
        world.spawn(Commander { side: 0 });
        let led = regiment(&mut world, 0, 0, Vec2::ZERO);
        let left = regiment(&mut world, 1, 3, Vec2::new(300.0, 0.0));
        regiment(&mut world, 0, 1, Vec2::new(200.0, 0.0));
        world.run_system_once(marshal).unwrap();
        assert_eq!(word(&world, led), Word::Stand, "it took a commanded side");
        assert_eq!(word(&world, left), Word::Attack(1));
    }

    #[test]
    fn the_marshal_leaves_a_rout_for_a_foe_still_standing_and_runs_it_down_last() {
        use rareicon_world::heart::Heart;
        let mut world = World::new();
        world.spawn(Commander { side: 1 });
        let hunter = regiment(&mut world, 0, 0, Vec2::ZERO);
        let running = regiment(&mut world, 1, 1, Vec2::new(100.0, 0.0));
        let standing = regiment(&mut world, 1, 2, Vec2::new(400.0, 0.0));
        let mut broken = Heart::default();
        while !broken.broken() {
            broken.struck_behind();
        }
        world.entity_mut(running).insert(broken);
        world.get_mut::<Regiment>(hunter).unwrap().word = Word::Attack(1);
        world.run_system_once(marshal).unwrap();
        assert_eq!(
            word(&world, hunter),
            Word::Attack(2),
            "it kept after the rout"
        );
        world.get_mut::<Regiment>(standing).unwrap().standing = 0;
        world.run_system_once(marshal).unwrap();
        assert_eq!(
            word(&world, hunter),
            Word::Attack(1),
            "it let the last of them go"
        );
    }

    #[test]
    fn a_side_sees_the_enemy_within_reach_of_its_own_and_loses_it_past_the_slack() {
        let sight = array::sighting();
        let mut world = World::new();
        let eye = soldier(&mut world, 0, 0, Vec2::ZERO);
        let near = soldier(&mut world, 1, 0, Vec2::new(sight.reach - 1.0, 0.0));
        let far = soldier(&mut world, 1, 1, Vec2::new(sight.reach + 1.0, 0.0));
        world.run_system_once(spot).unwrap();
        let seen = |world: &World, who| world.get::<SeenBy>(who).copied().unwrap_or_default();
        assert!(seen(&world, near).by(0));
        assert!(!seen(&world, far).by(0));
        assert!(
            !seen(&world, near).by(1),
            "a side's sight was given to its own"
        );
        assert!(
            seen(&world, eye).by(1),
            "the enemy at arm's length saw nothing"
        );

        world.get_mut::<Position>(near).unwrap().0.x = sight.reach + sight.slack / 2.0;
        world.run_system_once(spot).unwrap();
        assert!(seen(&world, near).by(0), "one just past reach blinked out");
        world.get_mut::<Position>(near).unwrap().0.x = sight.reach + sight.slack + 1.0;
        world.run_system_once(spot).unwrap();
        assert!(!seen(&world, near).by(0));

        world
            .entity_mut(eye)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        world.get_mut::<Position>(near).unwrap().0.x = 10.0;
        world.run_system_once(spot).unwrap();
        assert!(!seen(&world, near).by(0), "a body on the ground kept watch");
    }

    #[test]
    fn an_outrider_sees_further_than_a_soldier() {
        let reach = array::reach_of(array::squads() - 1);
        assert!(reach > array::sighting().reach);
        let mut world = World::new();
        soldier(&mut world, 0, array::squads() - 1, Vec2::ZERO);
        let near = soldier(&mut world, 1, 1, Vec2::new(reach - 1.0, 0.0));
        let far = soldier(&mut world, 1, 2, Vec2::new(reach + 1.0, 0.0));
        world.run_system_once(spot).unwrap();
        let seen = |world: &World, who| world.get::<SeenBy>(who).copied().unwrap_or_default();
        assert!(seen(&world, near).by(0), "it saw no further than a soldier");
        assert!(!seen(&world, far).by(0));
    }

    #[test]
    fn at_night_a_side_sees_less_far() {
        let sight = array::sighting();
        let mut world = World::new();
        soldier(&mut world, 0, 0, Vec2::ZERO);
        let foe = soldier(&mut world, 1, 0, Vec2::new(sight.reach - 1.0, 0.0));
        let midnight = rareicon_world::WorldTime::from_days(3.0);
        world.insert_resource(crate::hours::Hours(midnight));
        world.run_system_once(spot).unwrap();
        let seen = world.get::<SeenBy>(foe).copied().unwrap_or_default();
        assert!(!seen.by(0), "the dark hid nothing");
        let night = rareicon_world::rule::sight_share(midnight.clock());
        world.get_mut::<Position>(foe).unwrap().0.x = sight.reach * night - 1.0;
        world.run_system_once(spot).unwrap();
        assert!(world.get::<SeenBy>(foe).unwrap().by(0));
    }

    #[test]
    fn a_foe_in_a_wood_is_seen_only_from_closer() {
        use rareicon_world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let wood = (0..64)
            .find_map(|n| {
                let at = ChunkCoord(IVec2::new(n % 8 - 4, n / 8 - 4) * 2);
                let patch = std::sync::Arc::new(rareicon_world::height::Patch::of(at));
                let span = CHUNK_TILES as i32;
                let tile = (0..span * span)
                    .map(|n| at.origin_tile() + IVec2::new(n % span, n / span))
                    .find(|tile| patch.wooded(*tile) == Some(true))?;
                let mut left = vec![patch];
                while !left.is_empty() {
                    left = rareicon_world::laid::lay(left);
                }
                Some(centre(tile))
            })
            .expect("no wood near the origin");
        let sight = array::sighting();
        let cover = rareicon_world::rule::cover_share(wood);
        assert!(cover < 1.0);
        let apart = sight.reach * (1.0 + cover) / 2.0;
        let mut world = World::new();
        soldier(&mut world, 0, 0, wood - Vec2::X * apart);
        let hidden = soldier(&mut world, 1, 0, wood);
        world.run_system_once(spot).unwrap();
        let seen = world.get::<SeenBy>(hidden).copied().unwrap_or_default();
        assert!(
            !seen.by(0),
            "a foe in the trees was seen from the open's reach"
        );

        let mut world = World::new();
        soldier(
            &mut world,
            0,
            0,
            wood - Vec2::X * (sight.reach * cover - 1.0),
        );
        let close = soldier(&mut world, 1, 0, wood);
        world.run_system_once(spot).unwrap();
        let seen = world.get::<SeenBy>(close).copied().unwrap_or_default();
        assert!(seen.by(0), "a foe in the trees was not seen from close by");
    }

    /// #60: the field's row paints a ford across the way between the lines
    /// and a wood at either end, and the rules every body already walks and
    /// hides by answer to them.
    #[test]
    fn a_mustered_army_has_a_ford_to_wade_and_a_wood_to_hide_in() {
        use rareicon_world::chunk::{ChunkCoord, TILE_SIZE, world_to_tile};
        let ground = ground();
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        for (soldier, at) in mustered() {
            let tile = world_to_tile(at);
            assert!(
                ground.holds(tile),
                "{soldier:?} mustered off the field at {at}"
            );
            assert!(
                !ground.ford(tile) && !ground.wood(tile),
                "{soldier:?} mustered in the ford or a wood"
            );
        }

        let ford = ground
            .ford_tiles()
            .max_by(|a, b| {
                rareicon_world::wade::depth(*a).total_cmp(&rareicon_world::wade::depth(*b))
            })
            .expect("the field has a ford");
        let wading = rareicon_world::wade::pace_share(
            centre(ford),
            mmorpg_net::dim2::Storey::GROUND,
            Default::default(),
        );
        assert!(wading < 1.0, "the ford does not slow a body in it");
        let dry = rareicon_world::wade::pace_share(
            ground.line(0),
            mmorpg_net::dim2::Storey::GROUND,
            Default::default(),
        );
        assert!(wading < dry, "the ford is no slower than the open field");

        let mut chunks: Vec<ChunkCoord> = ground.wood_tiles().map(ChunkCoord::from_tile).collect();
        chunks.sort_by_key(|chunk| (chunk.0.x, chunk.0.y));
        chunks.dedup();
        let mut left: Vec<_> = chunks
            .into_iter()
            .map(|at| std::sync::Arc::new(rareicon_world::height::Patch::of(at)))
            .collect();
        while !left.is_empty() {
            left = rareicon_world::laid::lay(left);
        }
        let wood = ground
            .wood_tiles()
            .map(centre)
            .find(|at| rareicon_world::rule::cover_share(*at) < 1.0)
            .expect("nowhere in the field's woods hides a body");
        let sight = array::sighting();
        let cover = rareicon_world::rule::cover_share(wood);
        let apart = sight.reach * (1.0 + cover) / 2.0;
        let mut world = World::new();
        soldier(&mut world, 0, 0, wood - Vec2::X * apart);
        let hidden = soldier(&mut world, 1, 0, wood);
        world.run_system_once(spot).unwrap();
        let seen = world.get::<SeenBy>(hidden).copied().unwrap_or_default();
        assert!(
            !seen.by(0),
            "a body in the field's wood was seen from the open's reach"
        );
    }

    #[test]
    fn under_the_fog_the_marshal_marches_on_the_enemy_until_it_sees_them() {
        let mut world = World::new();
        world.spawn(Commander { side: 1 });
        let mut rooms = RoomAllocator::default();
        world.insert_resource(SideRooms::allocate(&mut rooms));
        let ours = regiment(&mut world, 0, 2, front_of(field(), 0));
        regiment(&mut world, 1, 4, front_of(field(), 1));
        let hidden = soldier(&mut world, 1, 4, front_of(field(), 1));
        world.run_system_once(marshal).unwrap();
        let regiment = *world.get::<Regiment>(ours).unwrap();
        assert_eq!(
            regiment.word,
            Word::Stand,
            "it went for a foe it could not see"
        );
        assert!(
            regiment.anchor.distance(front_of(field(), 1))
                < f32::from(array::squads()) * array::lining().across,
            "it did not march on the enemy's line"
        );
        world.entity_mut(hidden).insert(SeenBy(1 << 0));
        world.run_system_once(marshal).unwrap();
        assert_eq!(word(&world, ours), Word::Attack(4));
    }

    #[test]
    fn with_no_commander_at_all_both_sides_act() {
        let mut world = World::new();
        let one = regiment(&mut world, 0, 2, Vec2::ZERO);
        let other = regiment(&mut world, 1, 4, Vec2::new(300.0, 0.0));
        world.run_system_once(marshal).unwrap();
        assert_eq!(word(&world, one), Word::Attack(4));
        assert_eq!(word(&world, other), Word::Attack(2));
    }

    #[test]
    fn the_marshal_goes_for_who_is_left_and_leaves_the_wiped_out() {
        let mut world = World::new();
        let left = regiment(&mut world, 1, 3, Vec2::new(300.0, 0.0));
        let gone = regiment(&mut world, 0, 0, Vec2::new(200.0, 0.0));
        world.get_mut::<Regiment>(gone).unwrap().standing = 0;
        regiment(&mut world, 0, 1, Vec2::ZERO);
        world.run_system_once(marshal).unwrap();
        assert_eq!(word(&world, left), Word::Attack(1));
    }

    #[test]
    fn the_marshal_orders_no_leaderless_squad() {
        let mut world = World::new();
        let lost = regiment(&mut world, 1, 3, Vec2::ZERO);
        world.entity_mut(lost).insert(Leaderless);
        regiment(&mut world, 0, 1, Vec2::X * 100.0);
        world.spawn(Commander { side: 0 });
        world.run_system_once(marshal).unwrap();
        assert_eq!(word(&world, lost), Word::Stand);
    }

    #[test]
    fn the_marshal_shares_its_squads_out_among_foes_as_near_as_each_other() {
        let mut world = World::new();
        world.spawn(Commander { side: 0 });
        regiment(&mut world, 0, 0, Vec2::new(300.0, 30.0));
        regiment(&mut world, 0, 1, Vec2::new(300.0, -30.0));
        let one = regiment(&mut world, 1, 0, Vec2::ZERO);
        let other = regiment(&mut world, 1, 2, Vec2::ZERO);
        world.run_system_once(marshal).unwrap();
        assert_ne!(word(&world, one), word(&world, other));
    }

    #[test]
    fn the_marshal_keeps_an_attack_under_way_and_ends_one_on_nobody() {
        let mut world = World::new();
        world.spawn(Commander { side: 0 });
        regiment(&mut world, 0, 0, Vec2::new(900.0, 0.0));
        regiment(&mut world, 0, 1, Vec2::new(100.0, 0.0));
        let on = regiment(&mut world, 1, 2, Vec2::ZERO);
        world.get_mut::<Regiment>(on).unwrap().word = Word::Attack(0);
        let lost = regiment(&mut world, 1, 3, Vec2::ZERO);
        world.get_mut::<Regiment>(lost).unwrap().word = Word::Attack(5);
        world.run_system_once(marshal).unwrap();
        assert_eq!(word(&world, on), Word::Attack(0));
        assert_eq!(word(&world, lost), Word::Attack(1));
    }

    #[test]
    fn the_marshal_brings_a_general_s_last_squad_back_while_a_foe_is_on_them() {
        let mut world = World::new();
        world.spawn(Commander { side: 0 });
        let at = Vec2::new(500.0, 0.0);
        general_body(&mut world, 1, 1, at);
        let first = regiment(&mut world, 1, 2, Vec2::ZERO);
        let last = regiment(&mut world, 1, 3, Vec2::ZERO);
        let foe = regiment(&mut world, 0, 0, at + Vec2::X * 100.0);
        world.run_system_once(marshal).unwrap();
        assert_eq!(word(&world, last), Word::Guard(1));
        assert_eq!(word(&world, first), Word::Attack(0));

        world.get_mut::<Regiment>(foe).unwrap().point = Vec2::X * 3000.0;
        world.run_system_once(marshal).unwrap();
        assert_eq!(word(&world, last), Word::Attack(0), "the danger passed");
    }

    #[test]
    fn a_squad_deals_its_places_front_first_to_whoever_is_left() {
        assert_eq!(dealt(0b11111, 0), 0);
        assert_eq!(dealt(0b11111, 4), 4);
        assert_eq!(dealt(0b11110, 1), 0, "a flank takes the middle");
        assert_eq!(dealt(0b11110, 3), 2, "the rear rank steps up");
        assert_eq!(dealt(0b11000, 4), 1);
    }

    #[test]
    fn the_rear_rank_steps_up_into_a_gap_in_the_front() {
        let (mut world, ours, _) = two_squads(1000.0);
        let front = enrolled(&mut world, ours, 1, field());
        let rear = enrolled(&mut world, ours, 3, field());
        look(&mut world);
        let was = post(&world, rear);
        world
            .entity_mut(front)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        look(&mut world);
        let regiment = world.get::<Regiment>(ours).unwrap();
        let spot = array::stand(regiment.point, regiment.facing, 1);
        assert_ne!(post(&world, rear), was);
        assert_eq!(post(&world, rear), spot);
    }

    #[test]
    fn a_squad_that_stirs_sends_each_rank_to_its_own_stand() {
        let (mut world, ours, _) = two_squads(1000.0);
        let bodies: Vec<(Entity, u8)> = (1..rareicon_world::squad::SCOUTS as u8)
            .map(|rank| (enrolled(&mut world, ours, rank, field()), rank))
            .collect();
        look(&mut world);
        let regiment = *world.get::<Regiment>(ours).unwrap();
        for (body, rank) in bodies {
            let place = dealt(regiment.ranks, rank);
            let spot = array::stand(regiment.point, regiment.facing, place);
            assert_eq!(post(&world, body), spot, "rank {rank}");
        }
    }

    #[test]
    fn a_second_squad_on_one_foe_takes_its_flank_facing_in() {
        let (mut world, ours, _) = two_squads(600.0);
        let beside = regiment(&mut world, 0, 1, field() - Vec2::X * 300.0);
        enrolled(&mut world, beside, 0, field() - Vec2::X * 300.0);
        for squad in [ours, beside] {
            world.get_mut::<Regiment>(squad).unwrap().word = Word::Attack(0);
        }
        look(&mut world);
        look(&mut world);
        let point = |who| world.get::<Regiment>(who).unwrap().point;
        let foe = field() + Vec2::X * 300.0;
        let (head, flank) = (point(ours), point(beside));
        let way = (foe - head).normalize();
        assert!(
            head.distance(flank) > array::drilled().file,
            "both on one spot"
        );
        assert!(
            (flank - foe).normalize().dot(way).abs() < 0.3,
            "{flank} is not at {foe}'s side"
        );
        let facing = world.get::<Regiment>(beside).unwrap().facing;
        assert!(
            facing.dot((foe - flank).normalize()) > 0.9,
            "the flank faces away"
        );
    }

    /// A squad of five at its places, walking and fighting as a war's do.
    fn line_of(app: &mut App, side: u8, squad: u8, point: Vec2) -> (Entity, Vec<Entity>) {
        let facing = array::faces(side);
        let led = regiment(app.world_mut(), side, squad, point);
        let bodies = (0..5_u8)
            .map(|rank| {
                let spot = array::stand(point, facing, usize::from(rank));
                let body = fighter(app, side, squad, spot);
                let mut conduct = *app.world().get::<Conduct>(body).unwrap();
                drill(&mut conduct, SquadStance::default());
                app.world_mut()
                    .entity_mut(body)
                    .insert((MemberOf(led), Rank(rank), conduct));
                body
            })
            .collect();
        (led, bodies)
    }

    #[test]
    fn two_squads_meet_as_lines_and_stay_lines_trading_blows() {
        let mut app = crowded();
        let middle = field();
        let (ours, mine) = line_of(&mut app, 0, 0, middle - Vec2::X * 90.0);
        let (theirs, foes) = line_of(&mut app, 1, 0, middle + Vec2::X * 90.0);
        general_body(app.world_mut(), 0, 0, middle - Vec2::X * 200.0);
        general_body(app.world_mut(), 1, 0, middle + Vec2::X * 200.0);
        for _ in 0..40 {
            look(app.world_mut());
            tick_and_jostle(&mut app, 15);
        }
        let aim = |who| app.world().get::<Regiment>(who).unwrap().aim;
        assert_eq!((aim(ours), aim(theirs)), (Some(0), Some(0)));
        for (front, back) in [(&mine, &foes), (&foes, &mine)] {
            let hurt = front.iter().filter(|who| {
                let health = app.world().get::<Health>(**who).unwrap();
                health.current < health.max
            });
            assert!(hurt.count() >= 2, "only a blow or two landed");
            // Every front-ranker is in reach of a foe: a line, and no gaps.
            for who in &front[..3] {
                let nearest = back
                    .iter()
                    .map(|foe| at(&app, *foe).distance(at(&app, *who)))
                    .fold(f32::INFINITY, f32::min);
                assert!(nearest <= GUARD_REACH + 4.0, "{nearest} from a foe");
            }
            for who in front.iter() {
                let place = post(app.world(), *who);
                let off = at(&app, *who).distance(place);
                assert!(off <= 16.0, "{off} off its place");
            }
        }
    }

    #[test]
    fn a_general_stands_behind_the_squads_they_lead_and_goes_with_them() {
        let at = field();
        let mut world = World::new();
        let wren = general_body(&mut world, 0, 1, at);
        let one = regiment(&mut world, 0, 2, at + Vec2::new(0.0, 56.0));
        regiment(&mut world, 0, 3, at + Vec2::new(0.0, -56.0));
        regiment(&mut world, 0, 0, at + Vec2::new(2000.0, 0.0));
        world.run_system_once(stand_generals).unwrap();
        let spot = array::behind(at, Vec2::X);
        assert_eq!(post(&world, wren), spot);

        world.get_mut::<Regiment>(one).unwrap().point.x += 400.0;
        world.run_system_once(stand_generals).unwrap();
        assert!(post(&world, wren).x > spot.x + 100.0);
    }

    #[test]
    fn a_dead_general_stays_where_they_fell() {
        let at = field();
        let mut world = World::new();
        let wren = general_body(&mut world, 0, 1, at);
        regiment(&mut world, 0, 2, at + Vec2::new(900.0, 0.0));
        world.entity_mut(wren).insert(Fallen::now());
        world.run_system_once(stand_generals).unwrap();
        assert_eq!(post(&world, wren), at);
    }

    /// A body a player's link holds, as a general's place would have it.
    fn party_of(world: &mut World, link: Entity, slot: u8) -> Entity {
        let control = ControlledBy {
            owner: link,
            lifetime: default(),
        };
        world
            .spawn((
                Companion {
                    owner: PlayerId(1),
                    slot,
                },
                Health::full(100),
                control,
            ))
            .id()
    }

    fn stand_in(world: &mut World, side: u8, nth: u8, at: Vec2, health: Health) -> Entity {
        let body = general_body(world, side, nth, at);
        world.entity_mut(body).insert(health);
        body
    }

    #[test]
    fn a_commander_s_own_body_and_party_take_the_generals_places() {
        let mut world = World::new();
        let (link, body) = arrive(&mut world, 1);
        world.entity_mut(link).insert(Commander { side: 0 });
        let wren = party_of(&mut world, link, 1);
        let ash = party_of(&mut world, link, 2);
        let (one, two, three) = (Vec2::X, Vec2::Y, Vec2::ONE);
        stand_in(&mut world, 0, 0, one, Health::full(200));
        stand_in(&mut world, 0, 1, two, Health::full(200));
        let hurt = Health {
            current: 50,
            max: 200,
        };
        stand_in(&mut world, 0, 2, three, hurt);
        let foe = stand_in(&mut world, 1, 0, -one, Health::full(200));
        world.run_system_once(seat).unwrap();
        world.flush();

        for (who, nth, at) in [(body, 0, one), (wren, 1, two), (ash, 2, three)] {
            assert_eq!(world.get::<General>(who), Some(&General { side: 0, nth }));
            assert_eq!(world.get::<Position>(who), Some(&Position(at)));
            let soldier = world.get::<Soldier>(who).unwrap();
            assert_eq!(soldier.squad, array::number_of(nth));
        }
        assert_eq!(world.get::<Health>(ash).unwrap().current, 25);
        assert_eq!(world.get::<Health>(body).unwrap().current, 100);
        assert_eq!(world.query::<&General>().iter(&world).count(), 4);
        assert!(world.get::<General>(foe).is_some());
    }

    #[test]
    fn a_general_whose_commander_left_stands_in_again_where_they_were() {
        let mut world = World::new();
        world.init_resource::<Parish>();
        world.init_resource::<RoomAllocator>();
        world.init_resource::<Vacated>();
        world.insert_resource(Mustered);
        world.add_observer(vacate);
        let (link, body) = arrive(&mut world, 1);
        world.entity_mut(link).insert(Commander { side: 0 });
        let hurt = Health {
            current: 100,
            max: 200,
        };
        stand_in(&mut world, 0, 0, Vec2::ONE, hurt);
        world.run_system_once(seat).unwrap();
        world.flush();
        assert!(world.resource::<Vacated>().0.is_empty());
        world.entity_mut(body).insert(Position(Vec2::X));
        world.despawn(body);
        world.run_system_once(restand).unwrap();
        world.flush();
        let general = General { side: 0, nth: 0 };
        let raised: Vec<(Vec2, Health)> = world
            .query::<(&General, &Position, &Health)>()
            .iter(&world)
            .filter(|(one, ..)| **one == general)
            .map(|(_, at, health)| (at.0, *health))
            .collect();
        assert_eq!(raised.len(), 1);
        assert_eq!(raised[0].0, Vec2::X);
        assert_eq!(raised[0].1.current * 2, raised[0].1.max);
    }

    #[test]
    fn a_joiner_relieves_a_general_who_died_with_a_dead_body() {
        let mut world = World::new();
        let (link, body) = arrive(&mut world, 1);
        world.entity_mut(link).insert(Commander { side: 1 });
        let dead = Health {
            current: 0,
            max: 200,
        };
        stand_in(&mut world, 1, 0, Vec2::ZERO, dead);
        world.run_system_once(seat).unwrap();
        assert!(world.get::<Health>(body).unwrap().is_dead());
    }

    #[test]
    fn a_body_with_no_side_is_no_general() {
        let mut world = World::new();
        let (_, body) = arrive(&mut world, 1);
        stand_in(&mut world, 0, 0, Vec2::ZERO, Health::full(200));
        world.run_system_once(seat).unwrap();
        assert!(world.get::<General>(body).is_none());
    }

    #[test]
    fn a_general_is_a_foe_and_a_foe_can_kill_them() {
        let mut app = battle();
        let here = field();
        let foe = fighter(&mut app, 1, 0, here + Vec2::new(16.0, 0.0));
        let wren = fighter(&mut app, 0, array::number_of(1), here);
        app.world_mut()
            .entity_mut(wren)
            .insert((General { side: 0, nth: 1 }, Health::full(30)));
        tick(&mut app, 3);
        assert_eq!(goal(&app, foe), Goal::Fight(wren));
        tick(&mut app, 600);
        let health = app.world().get::<Health>(wren).unwrap();
        let fell = health.is_dead() || app.world().get::<Downed>(wren).is_some();
        assert!(fell, "still up on {}", health.current);
    }

    /// A commander's body keeps the mark of who is steering it, and still only
    /// the walker moves it: nothing a key does reaches a general.
    #[test]
    fn a_general_with_a_link_walks_where_they_are_sent() {
        let mut app = battle();
        let here = field();
        let body = fighter(&mut app, 0, array::number_of(0), here);
        let to = here + Vec2::new(-200.0, 0.0);
        app.world_mut()
            .entity_mut(body)
            .insert((mmorpg_net::dim2::Driven, General { side: 0, nth: 0 }));
        let mut posted = app.world().get::<Posted>(body).unwrap().clone();
        send(&mut posted, to);
        app.world_mut().entity_mut(body).insert(posted);
        tick(&mut app, 300);
        assert!(at(&app, body).distance(to) <= GUARD_REACH);
    }

    #[test]
    fn a_march_for_a_squad_you_do_not_own_moves_nothing() {
        let mine = Commander { side: 0 };
        let (here, there) = (Vec2::new(-100.0, 0.0), Vec2::new(100.0, 0.0));
        let to = Vec2::new(900.0, 900.0);
        let mut world = World::new();
        let ours = soldier(&mut world, 0, 1, here);
        let same_number = soldier(&mut world, 1, 1, there);
        let theirs_alone = soldier(&mut world, 1, 2, there);

        let foreign = March {
            squads: vec![2],
            to,
            ..march()
        };
        ordered(&mut world, foreign, Some(mine));
        assert_eq!(post(&world, ours), here);
        assert_eq!(post(&world, theirs_alone), there, "a squad of the enemy's");

        let number_both_have = March {
            squads: vec![1],
            to,
            ..march()
        };
        ordered(&mut world, number_both_have.clone(), None);
        assert_eq!(post(&world, ours), here, "a link that leads nothing");
        assert_eq!(post(&world, same_number), there);

        ordered(&mut world, number_both_have, Some(mine));
        assert_eq!(post(&world, ours), to);
        assert_eq!(post(&world, same_number), there, "the enemy's squad 1");
    }

    #[test]
    fn a_march_to_nowhere_moves_nothing_and_past_the_field_stops_at_its_edge() {
        use mmorpg_net::view::FIELD_REACH;
        let middle = Vec2::new(100.0, 200.0);
        let to = |to: Vec2| March {
            squads: vec![1],
            to,
            ..march()
        };
        for nowhere in [Vec2::NAN, Vec2::new(0.0, f32::NAN), Vec2::INFINITY] {
            assert_eq!(heard(to(nowhere), middle), None, "{nowhere}");
        }
        assert_eq!(heard(to(middle), middle), Some(to(middle)));
        let past = Vec2::new(1.0e9, -1.0e9);
        let edge = middle + Vec2::new(FIELD_REACH, -FIELD_REACH);
        assert_eq!(heard(to(past), middle), Some(to(edge)));

        let mut world = World::new();
        let here = Vec2::new(-100.0, 0.0);
        let ours = soldier(&mut world, 0, 1, here);
        let side = Commander { side: 0 };
        if let Some(order) = heard(to(Vec2::NAN), middle) {
            ordered(&mut world, order, Some(side));
        }
        assert_eq!(post(&world, ours), here);
        ordered(&mut world, heard(to(past), middle).unwrap(), Some(side));
        assert_eq!(post(&world, ours), edge);
    }

    #[test]
    fn a_march_keeps_only_squads_there_are_and_each_once() {
        let to = Vec2::ZERO;
        let order = March {
            squads: vec![4, 200, 1, 4, array::squads(), 1],
            to,
            ..march()
        };
        let squads = heard(order, to).unwrap().squads;
        assert_eq!(squads, vec![4, 1]);
    }

    pub(super) fn arrive(world: &mut World, peer: u64) -> (Entity, Entity) {
        world.init_resource::<Held>();
        let link = world
            .spawn((RemoteId(PeerId::Netcode(peer)), Connected))
            .id();
        let body = world
            .spawn((
                PlayerId(peer),
                Health::full(100),
                ControlledBy {
                    owner: link,
                    lifetime: default(),
                },
            ))
            .id();
        (link, body)
    }

    fn side_of(world: &World, link: Entity) -> Option<u8> {
        world.get::<Commander>(link).map(|led| led.side)
    }

    #[test]
    fn each_side_goes_to_one_link_and_the_rest_watch() {
        let mut world = World::new();
        let (one, _) = arrive(&mut world, 1);
        world.run_system_once(enlist).unwrap();
        let (two, _) = arrive(&mut world, 2);
        world.run_system_once(enlist).unwrap();
        let (three, _) = arrive(&mut world, 3);
        world.run_system_once(enlist).unwrap();
        assert_eq!(side_of(&world, one), Some(0));
        assert_eq!(side_of(&world, two), Some(1));
        assert_eq!(side_of(&world, three), None);
    }

    #[test]
    fn a_side_waits_for_the_player_who_held_it_and_not_the_next_link() {
        let mut world = World::new();
        let (one, _) = arrive(&mut world, 1);
        world.run_system_once(enlist).unwrap();
        let (two, _) = arrive(&mut world, 2);
        world.run_system_once(enlist).unwrap();
        let (three, _) = arrive(&mut world, 3);
        world.run_system_once(enlist).unwrap();
        assert_eq!(side_of(&world, two), Some(1));

        world.despawn(one);
        world.run_system_once(enlist).unwrap();
        world.flush();
        assert_eq!(side_of(&world, three), None, "the watcher took a held side");

        let (back, _) = arrive(&mut world, 1);
        world.run_system_once(enlist).unwrap();
        world.flush();
        assert_eq!(
            side_of(&world, back),
            Some(0),
            "player 1 came back to nothing"
        );
        assert_eq!(side_of(&world, two), Some(1));
        assert_eq!(side_of(&world, three), None);
    }

    #[test]
    fn a_commander_keeps_the_health_their_body_came_with() {
        let mut world = World::new();
        let (_, body) = arrive(&mut world, 1);
        world.run_system_once(enlist).unwrap();
        assert_eq!(world.get::<Health>(body).unwrap().max, 100);
    }

    #[test]
    fn a_body_kept_past_its_link_takes_no_side() {
        let mut world = World::new();
        let (link, _) = arrive(&mut world, 1);
        world.despawn(link);
        world.run_system_once(enlist).unwrap();
        assert_eq!(world.query::<&Commander>().iter(&world).count(), 0);
    }

    #[test]
    fn an_order_moves_only_its_commander_s_own_squads() {
        let order = March {
            squads: vec![4, 1],
            to: Vec2::ZERO,
            ..march()
        };
        let soldier = |side, squad| Soldier { side, squad };
        assert_eq!(heeds(&order, 0, &soldier(0, 1)), Some(1));
        assert_eq!(heeds(&order, 0, &soldier(0, 2)), None);
        assert_eq!(
            heeds(&order, 0, &soldier(1, 1)),
            None,
            "the enemy's squad 1"
        );
    }

    #[test]
    fn the_armies_stand_either_side_of_the_field() {
        let middle = Vec2::new(10.0, 20.0);
        let (one, two) = (front_of(middle, 0), front_of(middle, 1));
        assert_eq!((one + two) / 2.0, middle);
        assert_eq!(one.distance(two), FRONT * 2.0);
    }

    #[test]
    fn an_army_stands_at_its_middle_and_none_stands_nowhere() {
        assert_eq!(middle_of(std::iter::empty()), None);
        let army = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 20.0)];
        assert_eq!(middle_of(army.into_iter()), Some(Vec2::new(5.0, 10.0)));
    }

    #[test]
    fn a_war_ends_when_a_side_has_nobody_left_who_stands_and_fights() {
        assert_eq!(loser([30, 30]), None);
        assert_eq!(loser([20, 0]), Some(1));
        assert_eq!(loser([0, 12]), Some(0));
        let mustered = f32::from(array::squads()) * rareicon_world::squad::SCOUTS as f32;
        let last = (rareicon_world::heart::rule().yields * mustered).floor() as u16;
        assert_eq!(loser([30, last]), Some(1), "a quarter left holds on");
        assert_eq!(loser([30, last + 1]), None);
        assert_eq!(outcome(0, None), None);
        assert_eq!(outcome(0, Some(1)), Some(true));
        assert_eq!(outcome(1, Some(1)), Some(false));
    }

    #[test]
    fn a_side_whose_every_soldier_is_broken_has_nobody_holding() {
        let (up, holding) = counted([(0, false), (0, true), (1, true), (1, true)].into_iter());
        assert_eq!(up, [2, 2]);
        assert_eq!(holding, [1, 0]);
    }

    #[test]
    fn a_march_moves_the_beat_a_squad_walks() {
        let rows = rareicon_world::squad::squads();
        let mut posted = Posted(rows[0].clone());
        let to = Vec2::new(4000.0, -1200.0);
        send(&mut posted, to);
        assert_eq!(posted.0.post.at, to);
        assert_eq!(&*posted.0.beat, &[to]);
        assert_eq!(&*posted.0.night, &[to]);
    }

    /// Everything a soldier's fight and walk take, beat and all.
    #[test]
    fn a_commander_is_told_a_squad_on_the_march_marches_whatever_it_was_told() {
        let mut regiment = Regiment::raised(0, 1, Vec2::ZERO, Vec2::X);
        regiment.word = Word::Attack(4);
        let mut world = World::new();
        soldier(&mut world, 0, 1, field());
        set_off(
            &mut world,
            March {
                squads: vec![1],
                to: field() + Vec2::X * 600.0,
                ..march()
            },
            Some(Commander { side: 0 }),
        );
        let marching = banner(&mut world).unwrap();
        assert_eq!(doing(&regiment, Some(&marching)), SquadDoing::March);
        assert_eq!(doing(&regiment, None), SquadDoing::Attack(4));
        regiment.word = Word::Stand;
        assert_eq!(doing(&regiment, None), SquadDoing::Stand);
    }

    pub(super) fn battle() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            crate::band::BandPlugin,
            crate::near::NearPlugin,
        ))
        .init_resource::<crate::ground::Ground>()
        .init_resource::<crate::hours::Hours>()
        .init_resource::<crate::route::Routes>()
        .add_message::<crate::combat::Landed>()
        .add_message::<crate::tools::Struck>()
        .init_resource::<Menaces>()
        .add_plugins((crate::navigate::NavPlugin, crate::squads::SquadPlugin))
        .add_systems(
            FixedUpdate,
            (blows, menaces, decide, act::act)
                .chain()
                .after(crate::near::NearSet)
                .in_set(NavSet::Decide),
        )
        .add_systems(
            FixedUpdate,
            (
                crate::combat::land.after(act::act),
                mmorpg_net::dim2::unplant.after(NavSet::Decide),
            ),
        );
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        app
    }

    pub(super) fn tick(app: &mut App, ticks: usize) {
        for _ in 0..ticks {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(Duration::from_secs_f32(1.0 / 30.0));
            // Only an app that spreads routes has one.
            let _ = app.world_mut().try_run_schedule(FixedFirst);
            app.world_mut().run_schedule(FixedUpdate);
            app.world_mut().flush();
        }
    }

    /// One of `side` who fights and walks, with health for a whole test.
    pub(super) fn fighter(app: &mut App, side: u8, squad: u8, at: Vec2) -> Entity {
        let band = app.world_mut().spawn_empty().id();
        let who = soldier(app.world_mut(), side, squad, at);
        let mut posted = app.world().get::<Posted>(who).unwrap().clone();
        send(&mut posted, at);
        app.world_mut().entity_mut(who).insert((
            posted,
            Acts,
            InBand(band),
            Velocity(Vec2::ZERO),
            Storey::GROUND,
            Health::full(60_000),
        ));
        who
    }

    pub(super) fn goal(app: &App, who: Entity) -> Goal {
        app.world().get::<Conduct>(who).unwrap().goal
    }

    fn at(app: &App, who: Entity) -> Vec2 {
        app.world().get::<Position>(who).unwrap().0
    }

    fn order(app: &mut App, side: u8, squad: u8, to: Vec2) {
        let march = March {
            squads: vec![squad],
            to,
            ..march()
        };
        ordered(app.world_mut(), march, Some(Commander { side }));
    }

    fn walk_out(app: &mut App, who: Entity) {
        for _ in 0..900 {
            if !matches!(goal(app, who), Goal::March(_)) {
                return;
            }
            tick(app, 1);
        }
        panic!("it never arrived, stood at {}", at(app, who));
    }

    #[test]
    fn a_soldier_in_a_march_walks_on_without_stopping_at_every_tile() {
        let mut app = battle();
        let start = array::open_near(front_of(field(), 0));
        let who = fighter(&mut app, 0, 1, start);
        let to = start - array::faces(0) * 400.0;
        set_off(
            app.world_mut(),
            March {
                squads: vec![1],
                to,
                ..march()
            },
            Some(Commander { side: 0 }),
        );
        let second = usize::from(mmorpg_net::TICK_HZ);
        let (mut stood, mut ticks, mut was) = (0, 0, at(&app, who));
        for nth in 0..20 * second {
            walk_banners(app.world_mut(), 1.0 / second as f32);
            tick(&mut app, 1);
            let now = at(&app, who);
            let marching = banner(app.world_mut()).is_some_and(|one| one.at != one.goal);
            if marching && nth > 2 * second {
                ticks += 1;
                stood += usize::from(now.distance(was) < 0.1);
            }
            was = now;
        }
        assert!(ticks > 4 * second, "it marched for {ticks} ticks");
        assert!(stood * 50 < ticks, "it stood {stood} of {ticks} ticks");
    }

    fn engaged(app: &mut App, here: Vec2) -> (Entity, Entity) {
        let ours = fighter(app, 0, 0, here);
        let theirs = fighter(app, 1, 0, here + Vec2::new(16.0, 0.0));
        tick(app, 3);
        assert_eq!(goal(app, ours), Goal::Fight(theirs));
        assert_eq!(goal(app, theirs), Goal::Fight(ours));
        (ours, theirs)
    }

    #[test]
    fn a_march_takes_a_soldier_out_of_a_fight_and_to_the_order() {
        for side in 0..SIDES {
            let mut app = battle();
            let here = field();
            let to = here + Vec2::new(-200.0, 60.0);
            let (ours, theirs) = engaged(&mut app, here);
            let who = if side == 0 { ours } else { theirs };
            order(&mut app, side, 0, to);
            let Goal::March(spot) = goal(&app, who) else {
                panic!("it stayed in the fight");
            };
            assert_eq!(app.world().get::<Conduct>(who).unwrap().post, spot);
            tick(&mut app, 1);
            assert_eq!(goal(&app, who), Goal::March(spot), "the foe at arm's reach");
            walk_out(&mut app, who);
            // Its foe came after it, so its first step there may be at that.
            assert!(at(&app, who).distance(spot) <= GUARD_REACH * 2.0);
        }
    }

    #[test]
    fn a_soldier_marching_off_can_still_be_struck() {
        let mut app = battle();
        let here = field();
        let (ours, theirs) = engaged(&mut app, here);
        order(&mut app, 0, 0, here + Vec2::new(-300.0, 0.0));
        tick(&mut app, 1);
        let was = app.world().get::<Health>(ours).unwrap().current;
        tick(&mut app, 90);
        assert!(matches!(goal(&app, ours), Goal::March(_)));
        assert_eq!(goal(&app, theirs), Goal::Fight(ours));
        assert!(app.world().get::<Health>(ours).unwrap().current < was);
    }

    /// A foe that stands by, so only the marcher can have made a fight of it.
    fn bystander(app: &mut App, at: Vec2) -> Entity {
        let foe = fighter(app, 1, 0, at);
        app.world_mut().get_mut::<Conduct>(foe).unwrap().can = Can::empty();
        foe
    }

    #[test]
    fn a_marching_soldier_does_not_stop_for_a_foe_it_passes() {
        let mut app = battle();
        let here = field();
        let to = here + Vec2::new(240.0, 0.0);
        let by = here + Vec2::new(120.0, 8.0);
        let ours = fighter(&mut app, 0, 0, here);
        bystander(&mut app, by);
        order(&mut app, 0, 0, to);
        let mut nearest = f32::INFINITY;
        for _ in 0..900 {
            if !matches!(goal(&app, ours), Goal::March(_)) {
                break;
            }
            tick(&mut app, 1);
            nearest = nearest.min(at(&app, ours).distance(by));
        }
        assert!(nearest <= GUARD_REACH, "it never passed: {nearest}");
        assert!(at(&app, ours).distance(to) < at(&app, ours).distance(by));
    }

    #[test]
    fn an_arrived_soldier_fights_again() {
        let mut app = battle();
        let here = field();
        let to = here + Vec2::new(200.0, 0.0);
        let ours = fighter(&mut app, 0, 0, here);
        let foe = bystander(&mut app, to + Vec2::new(60.0, 0.0));
        order(&mut app, 0, 0, to);
        walk_out(&mut app, ours);
        tick(&mut app, 3);
        assert_eq!(goal(&app, ours), Goal::Fight(foe));
        tick(&mut app, 120);
        let struck = app.world().get::<Health>(foe).unwrap();
        assert!(struck.current < struck.max, "it never struck");
    }

    #[test]
    fn a_march_it_cannot_finish_ends_where_it_stuck() {
        let mut app = battle();
        let here = field();
        let (ours, theirs) = engaged(&mut app, here);
        order(&mut app, 0, 0, here + Vec2::new(-300.0, 0.0));
        tick(&mut app, 1);
        let now = rareicon_world::WorldTime::default();
        let mut headway = app.world_mut().get_mut::<Headway>(ours).unwrap();
        headway.give_up(here, now);
        tick(&mut app, 3);
        assert_eq!(goal(&app, ours), Goal::Fight(theirs));
    }

    #[test]
    fn a_new_order_forgets_the_last_one_given_up() {
        let mut app = battle();
        let here = field();
        let ours = fighter(&mut app, 0, 0, here);
        let now = rareicon_world::WorldTime::default();
        let mut headway = app.world_mut().get_mut::<Headway>(ours).unwrap();
        headway.give_up(here, now);
        order(&mut app, 0, 0, here + Vec2::new(-300.0, 0.0));
        tick(&mut app, 3);
        assert!(matches!(goal(&app, ours), Goal::March(_)));
    }

    #[test]
    fn an_order_for_a_squad_you_do_not_own_leaves_its_fight_alone() {
        let mut app = battle();
        let here = field();
        let (ours, theirs) = engaged(&mut app, here);
        let to = here + Vec2::new(-200.0, 0.0);
        order(&mut app, 0, 3, to);
        let nobody = March {
            squads: vec![0],
            to,
            ..march()
        };
        ordered(app.world_mut(), nobody, None);
        tick(&mut app, 3);
        assert_eq!(goal(&app, ours), Goal::Fight(theirs));
        assert_eq!(goal(&app, theirs), Goal::Fight(ours));
    }

    #[test]
    fn a_march_outranks_a_squad_falling_back_until_it_arrives() {
        let mut app = battle();
        let here = field();
        let to = here + Vec2::new(200.0, 0.0);
        let ours = fighter(&mut app, 0, 0, here);
        let band = app.world().get::<InBand>(ours).unwrap().0;
        app.world_mut().entity_mut(band).insert(Muster {
            standing: 1,
            of: 5,
            falling_back: true,
        });
        app.world_mut().entity_mut(ours).insert(Home(here));
        order(&mut app, 0, 0, to);
        walk_out(&mut app, ours);
        assert!(at(&app, ours).distance(here) > 100.0, "it went home");
        assert_eq!(goal(&app, ours), Goal::FallBack(here));
    }

    /// Nothing in a war's orders reaches a body that is no soldier: one of
    /// the watch on its beat keeps its fight, its post and its beat.
    #[test]
    fn a_body_outside_a_war_fights_as_it_did() {
        let mut app = battle();
        let here = field();
        let scout = fighter(&mut app, 0, 0, here);
        app.world_mut().entity_mut(scout).remove::<Soldier>();
        let foe = app
            .world_mut()
            .spawn((
                Beast {
                    npc: rareicon_world::sheet::NpcId::of("goblin"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(here + Vec2::new(16.0, 0.0)),
                Storey::GROUND,
                Health::full(60_000),
            ))
            .id();
        tick(&mut app, 3);
        assert_eq!(goal(&app, scout), Goal::Fight(foe));
        let post_was = app.world().get::<Conduct>(scout).unwrap().post;
        order(&mut app, 0, 0, here + Vec2::new(-200.0, 0.0));
        app.world_mut().spawn(Commander { side: 0 });
        app.world_mut().run_system_once(marshal).unwrap();
        tick(&mut app, 3);
        assert_eq!(goal(&app, scout), Goal::Fight(foe));
        assert_eq!(post(app.world(), scout), here);
        assert_eq!(app.world().get::<Conduct>(scout).unwrap().post, post_was);

        let band = app.world().get::<InBand>(scout).unwrap().0;
        app.world_mut().entity_mut(band).insert(Muster {
            standing: 1,
            of: 5,
            falling_back: true,
        });
        let home = here + Vec2::new(-200.0, 0.0);
        app.world_mut().entity_mut(scout).insert(Home(home));
        tick(&mut app, 1);
        assert_eq!(goal(&app, scout), Goal::FallBack(home));
    }

    fn mustered() -> Vec<(Soldier, Vec2)> {
        let mut world = World::new();
        world.init_resource::<Parish>();
        world.init_resource::<RoomAllocator>();
        world.spawn(PlayerId(1));
        world.run_system_once(muster).unwrap();
        world.flush();
        world
            .query_filtered::<(&Soldier, &Position), With<MemberOf>>()
            .iter(&world)
            .map(|(soldier, at)| (*soldier, at.0))
            .collect()
    }

    #[test]
    fn each_side_musters_its_generals_behind_its_squads_with_a_body_s_health() {
        let mut world = World::new();
        world.init_resource::<Parish>();
        world.init_resource::<RoomAllocator>();
        world.spawn(PlayerId(1));
        world.run_system_once(muster).unwrap();
        world.flush();
        let generals: Vec<(General, Vec2, u16)> = world
            .query::<(&General, &Position, &Health)>()
            .iter(&world)
            .map(|(general, at, health)| (*general, at.0, health.max))
            .collect();
        assert_eq!(generals.len(), usize::from(SIDES * array::generals()));
        let middle = field();
        for (general, at, health) in generals {
            let toward = array::faces(general.side);
            let line = (front_of(middle, general.side) - middle).dot(toward);
            assert!((at - middle).dot(toward) < line, "{at}");
            assert_eq!(health, *crate::companions::COMPANION_HEALTH);
        }
        let mut regiments = world.query::<&Regiment>();
        assert_eq!(
            regiments.iter(&world).count(),
            usize::from(SIDES * array::squads())
        );
    }

    #[test]
    fn a_mustered_army_starts_each_soldier_on_open_ground_of_its_own() {
        let army = mustered();
        let scouts = rareicon_world::squad::SCOUTS;
        assert_eq!(army.len(), usize::from(SIDES * array::squads()) * scouts);
        for (nth, (_, one)) in army.iter().enumerate() {
            assert!(rareicon_world::height::walkable(world_to_tile(*one)));
            for (_, other) in &army[nth + 1..] {
                assert!(
                    one.distance(*other) >= array::drilled().file - 0.01,
                    "{one}, {other}"
                );
            }
        }
    }

    #[test]
    fn a_mustered_soldier_is_posted_at_its_own_place_in_the_line() {
        let mut world = World::new();
        world.init_resource::<Parish>();
        world.init_resource::<RoomAllocator>();
        world.spawn(PlayerId(1));
        world.run_system_once(muster).unwrap();
        world.flush();
        let middle = field();
        let mut soldiers = world.query_filtered::<(&Soldier, &Rank, &Posted), With<MemberOf>>();
        for (soldier, rank, posted) in soldiers.iter(&world) {
            let spot = array::place(
                array::Shape::Line,
                front_of(middle, soldier.side),
                array::faces(soldier.side),
                usize::from(soldier.squad),
                usize::from(array::squads()),
                usize::from(rank.0),
            );
            assert_eq!(posted.0.post.at, spot, "{soldier:?} rank {}", rank.0);
        }
    }

    #[test]
    fn a_mustered_side_stands_its_own_side_of_the_field_with_squads_apart() {
        let army = mustered();
        let middle = field();
        for (soldier, at) in &army {
            let toward = array::faces(soldier.side);
            assert!((*at - middle).dot(toward) < 0.0, "over the field at {at}");
            for (other, there) in &army {
                let squadmate = other.side == soldier.side && other.squad == soldier.squad;
                let reach = array::drilled().file * 2.5;
                assert_eq!(at.distance(*there) < reach, squadmate, "{at}, {there}");
            }
        }
    }

    #[test]
    fn a_broken_squad_runs_for_home_behind_its_side_s_muster_line() {
        let mut app = battle();
        app.init_resource::<Parish>()
            .init_resource::<RoomAllocator>();
        app.world_mut().spawn(PlayerId(1));
        app.world_mut().run_system_once(muster).unwrap();
        app.world_mut().flush();
        let middle = field();
        let (who, band, home) = app
            .world_mut()
            .query::<(Entity, &Soldier, &InBand, &Home, &Position)>()
            .iter(app.world())
            .find(|(_, soldier, ..)| soldier.side == 0)
            .map(|(who, _, band, home, at)| {
                let toward = array::faces(0);
                let line = (front_of(middle, 0) - middle).dot(toward);
                assert!(
                    (home.0 - middle).dot(toward) < line - FRONT,
                    "home at {}",
                    home.0
                );
                assert!((home.0 - at.0).dot(toward) < 0.0, "home ahead of it");
                (who, band.0, home.0)
            })
            .expect("nobody mustered");
        let others: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<Soldier>>()
            .iter(app.world())
            .filter(|one| *one != who)
            .collect();
        for one in others {
            app.world_mut().entity_mut(one).remove::<Conduct>();
        }
        app.world_mut().entity_mut(band).insert(Muster {
            standing: 1,
            of: 5,
            falling_back: true,
        });
        let was = at(&app, who).distance(home);
        tick(&mut app, 30);
        assert_eq!(goal(&app, who), Goal::FallBack(home));
        assert!(at(&app, who).distance(home) < was, "it stood its ground");
    }

    /// A rank of `squad` of `side`, walking and fighting, at its place.
    fn ranked(app: &mut App, side: u8, squad: u8, rank: u8, to: Vec2, count: usize) -> Entity {
        let spot = array::place(
            array::Shape::Line,
            to,
            array::faces(side),
            usize::from(squad),
            count,
            usize::from(rank),
        );
        let who = fighter(app, side, squad, spot);
        app.world_mut().entity_mut(who).insert(Rank(rank));
        who
    }

    fn crowded() -> App {
        let mut app = battle();
        app.add_plugins(crate::crowd::CrowdPlugin);
        app
    }

    fn tick_and_jostle(app: &mut App, ticks: usize) {
        for _ in 0..ticks {
            tick(app, 1);
            app.world_mut().run_schedule(FixedPostUpdate);
        }
    }

    fn army_of(app: &mut App, side: u8, to: Vec2, squads: u8) -> Vec<Entity> {
        (0..squads)
            .flat_map(|squad| (0..5).map(move |rank| (squad, rank)))
            .map(|(squad, rank)| ranked(app, side, squad, rank, to, usize::from(squads)))
            .collect()
    }

    #[test]
    fn soldiers_at_rest_do_not_stir() {
        let mut app = crowded();
        let army = army_of(&mut app, 0, field(), 2);
        let before: Vec<Vec2> = army.iter().map(|who| at(&app, *who)).collect();
        tick_and_jostle(&mut app, 150);
        let after: Vec<Vec2> = army.iter().map(|who| at(&app, *who)).collect();
        assert_eq!(before, after);
    }

    #[test]
    fn a_march_arrives_in_the_shape_it_set_off_in_and_stays_there() {
        let mut app = crowded();
        let here = field();
        let army = army_of(&mut app, 0, here, 2);
        let to = here + Vec2::new(-260.0, 40.0);
        let march = March {
            squads: vec![0, 1],
            to,
            ..march()
        };
        ordered(app.world_mut(), march, Some(Commander { side: 0 }));
        let posts: Vec<Vec2> = army.iter().map(|who| post(app.world(), *who)).collect();
        for (nth, one) in posts.iter().enumerate() {
            for other in &posts[nth + 1..] {
                assert!(
                    one.distance(*other) >= array::drilled().file - 0.01,
                    "one place twice"
                );
            }
        }
        tick_and_jostle(&mut app, 420);
        let held = rareicon_world::line::HOLDS_STATION;
        let stood: Vec<Vec2> = army.iter().map(|who| at(&app, *who)).collect();
        for (one, post) in stood.iter().zip(&posts) {
            assert!(one.distance(*post) <= held + 0.5, "{one} is off {post}");
        }
        tick_and_jostle(&mut app, 60);
        let still: Vec<Vec2> = army.iter().map(|who| at(&app, *who)).collect();
        assert_eq!(stood, still, "it did not settle");
    }

    #[test]
    fn squads_keep_to_their_own_side_of_the_line_whatever_order_they_are_named() {
        for squads in [vec![0, 1], vec![1, 0]] {
            let mut world = World::new();
            let north = soldier(&mut world, 0, 0, Vec2::new(-100.0, 100.0));
            let south = soldier(&mut world, 0, 1, Vec2::new(-100.0, -100.0));
            let march = March {
                squads,
                to: field() + Vec2::X * 200.0,
                ..march()
            };
            ordered(&mut world, march, Some(Commander { side: 0 }));
            assert!(post(&world, north).y > post(&world, south).y);
        }
    }

    pub(super) fn banner(world: &mut World) -> Option<Banner> {
        let mut banners = world.query::<&Banner>();
        banners.iter(world).next().cloned()
    }

    #[test]
    fn a_long_march_forms_up_where_the_army_stands_and_a_short_one_goes_straight() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        let ours = soldier(&mut world, 0, 1, here);
        let far = here + Vec2::new(600.0, 0.0);
        set_off(
            &mut world,
            March {
                squads: vec![1],
                to: far,
                ..march()
            },
            Some(side),
        );
        let raised = banner(&mut world).expect("a long march raised no banner");
        assert_eq!(raised.goal, far);
        assert!(
            post(&world, ours).distance(here) < array::drilled().file,
            "it was sent off alone"
        );

        let mut world = World::new();
        let ours = soldier(&mut world, 0, 1, here);
        let near = here + Vec2::new(array::marching().shortest / 2.0, 0.0);
        set_off(
            &mut world,
            March {
                squads: vec![1],
                to: near,
                ..march()
            },
            Some(side),
        );
        let stood = banner(&mut world).expect("a short march stood no banner");
        assert_eq!(stood.at, stood.goal, "a short march walked its point");
        assert_eq!(post(&world, ours), near);
    }

    #[test]
    fn each_soldier_told_to_march_is_sent_to_its_own_place() {
        let here = field();
        for to in [
            here + Vec2::new(600.0, 0.0),
            here + Vec2::new(array::marching().shortest / 2.0, 0.0),
        ] {
            for shape in [array::Shape::Line, array::Shape::Column] {
                let mut world = World::new();
                let mut bodies = Vec::new();
                for squad in [1_u8, 2] {
                    let at = here + Vec2::Y * f32::from(squad) * 120.0;
                    let led = regiment(&mut world, 0, squad, at);
                    for rank in 0..rareicon_world::squad::SCOUTS as u8 {
                        bodies.push((enrolled(&mut world, led, rank, at), squad, rank));
                    }
                }
                let order = March {
                    squads: vec![1, 2],
                    to,
                    shape,
                    ..march()
                };
                set_off(&mut world, order, Some(Commander { side: 0 }));
                let raised = banner(&mut world).expect("no banner");
                for (body, squad, rank) in bodies {
                    let (_, place) = raised
                        .squads
                        .iter()
                        .find(|(one, _)| *one == squad)
                        .copied()
                        .expect("a squad left off its banner");
                    let spot = array::place(
                        shape,
                        raised.at,
                        raised.facing,
                        place,
                        raised.count,
                        usize::from(rank),
                    );
                    assert_eq!(post(&world, body), spot, "squad {squad} rank {rank}");
                }
            }
        }
    }

    #[test]
    fn a_march_waits_on_its_bodies_and_gives_up_on_them_in_the_end() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        let ours = soldier(&mut world, 0, 1, here);
        let to = here + Vec2::new(600.0, 0.0);
        set_off(
            &mut world,
            March {
                squads: vec![1],
                to,
                ..march()
            },
            Some(side),
        );
        let start = banner(&mut world).unwrap().at;
        let rule = array::marching();

        walk_banners(&mut world, 1.0);
        let walked = banner(&mut world).unwrap().at;
        assert!(
            walked.distance(start) > 0.0,
            "a body at its place was not walked on"
        );
        assert!(
            walked.distance(start) <= rule.pace + 0.01,
            "it outran a walk"
        );

        world.get_mut::<Position>(ours).unwrap().0 = here - Vec2::new(400.0, 0.0);
        walk_banners(&mut world, 1.0);
        assert_eq!(
            banner(&mut world).unwrap().at,
            walked,
            "it walked off without its body"
        );

        walk_banners(&mut world, rule.waits);
        assert_eq!(banner(&mut world), None, "it waited for good");
        assert_eq!(post(&world, ours), to);
    }

    #[test]
    fn a_line_through_a_gap_goes_as_a_column_and_arrives_a_line() {
        let side = 0;
        let here = field();
        let tile = rareicon_world::TILE_SIZE as f32;
        let gap = (-150..150)
            .flat_map(|x| (-150..150).map(move |y| here + Vec2::new(x as f32, y as f32) * tile))
            .find(|at| {
                rareicon_world::height::walkable(rareicon_world::world_to_tile(*at))
                    && array::walks_as(
                        array::Shape::Line,
                        *at,
                        *at + Vec2::X * array::lining().across,
                        Vec2::X,
                        3,
                    ) == array::Shape::Column
            })
            .expect("no narrow ground near the field");
        let mut world = World::new();
        let squads = [0, 1, 2];
        let mut bodies = Vec::new();
        for squad in squads {
            regiment(&mut world, side, squad, here);
            let at = here + Vec2::Y * (f32::from(squad) - 1.0) * array::lining().across;
            bodies.push(soldier(&mut world, side, squad, at));
        }
        let to = here + Vec2::X * 600.0;
        set_off(
            &mut world,
            March {
                squads: squads.to_vec(),
                to,
                ..march()
            },
            Some(Commander { side }),
        );
        {
            let mut banners = world.query::<&mut Banner>();
            let mut raised = banners.single_mut(&mut world).unwrap();
            raised.at = gap;
            raised.goal = gap + Vec2::X * 600.0;
            raised.facing = Vec2::X;
        }
        walk_banners(&mut world, 0.01);
        let narrowed = banner(&mut world).unwrap();
        assert_eq!(narrowed.walks, array::Shape::Column, "it went in abreast");
        assert_eq!(narrowed.shape, array::Shape::Line, "it forgot its order");
        let mut places: Vec<usize> = narrowed.squads.iter().map(|(_, place)| *place).collect();
        places.sort_unstable();
        assert_eq!(places, vec![0, 1, 2], "two squads were dealt one place");

        {
            let mut banners = world.query::<&mut Banner>();
            let mut raised = banners.single_mut(&mut world).unwrap();
            raised.at = to - Vec2::X;
            raised.goal = to;
            raised.waited = array::marching().waits;
        }
        walk_banners(&mut world, array::marching().waits + 1.0);
        assert_eq!(banner(&mut world), None, "it never arrived");
        let mut across: Vec<f32> = bodies.iter().map(|one| post(&world, *one).y).collect();
        across.sort_by(f32::total_cmp);
        for pair in across.windows(2) {
            assert!(
                pair[1] - pair[0] > array::lining().across / 2.0,
                "it arrived as a column: {across:?}"
            );
        }
    }

    /// A pass in the real ground near the field: a spot too narrow for six
    /// squads abreast, with open ground either side of it `out` away on one
    /// straight walk, and the way through it.
    fn pass(out: f32) -> (Vec2, Vec2, Vec2) {
        use rareicon_world::height::walkable;
        let tile = rareicon_world::TILE_SIZE as f32;
        let count = usize::from(array::squads());
        let across = array::lining().across;
        let shape = array::Shape::Line;
        // Nothing drawn in: a line whose end is walled off stands its end
        // squads on top of each other, and that is no ground to come out on.
        let formed = |at: Vec2, way: Vec2| {
            let points: Vec<Vec2> = (0..count)
                .map(|nth| array::point(shape, at, way, nth, count))
                .collect();
            array::walks_as(shape, at, at + way * across, way, count) == shape
                && points
                    .windows(2)
                    .all(|pair| pair[0].distance(pair[1]) >= across - 0.5)
                && (0..count).all(|nth| {
                    (0..rareicon_world::squad::SCOUTS).all(|rank| {
                        let spot = array::place(shape, at, way, nth, count, rank);
                        walkable(rareicon_world::world_to_tile(spot))
                            && spot.distance(points[nth]) < across / 2.0
                    })
                })
        };
        let here = field();
        (-200..200)
            .flat_map(|x| (-200..200).map(move |y| here + Vec2::new(x as f32, y as f32) * tile))
            .flat_map(|gap| [Vec2::X, Vec2::Y].map(|way| (gap, way)))
            .find(|(gap, way)| {
                let (from, to) = (*gap - *way * out, *gap + *way * out);
                walkable(rareicon_world::world_to_tile(*gap))
                    && array::walks_as(shape, *gap, *gap + *way * across, *way, count)
                        == array::Shape::Column
                    && !rareicon_world::route::blocked(from, to, &rareicon_world::route::Unknown)
                    && formed(from, *way)
                    && formed(to, *way)
            })
            .map(|(gap, way)| (gap - way * out, gap + way * out, way))
            .expect("no pass near the field")
    }

    /// Six squads formed a line at `from`, set off through the pass to `to`.
    fn through_a_pass(from: Vec2, to: Vec2, way: Vec2) -> (App, Vec<Entity>) {
        let count = usize::from(array::squads());
        let mut app = crowded();
        app.add_plugins(crate::route::RoutePlugin);
        let mut army = Vec::new();
        for squad in 0..array::squads() {
            let point = array::point(array::Shape::Line, from, way, usize::from(squad), count);
            app.world_mut()
                .spawn(Regiment::raised(0, squad, point, way));
            for rank in 0..rareicon_world::squad::SCOUTS as u8 {
                let spot = array::place(
                    array::Shape::Line,
                    from,
                    way,
                    usize::from(squad),
                    count,
                    usize::from(rank),
                );
                let who = fighter(&mut app, 0, squad, spot);
                app.world_mut().entity_mut(who).insert(Rank(rank));
                army.push(who);
            }
        }
        let march = March {
            squads: (0..array::squads()).collect(),
            to,
            ..march()
        };
        set_off(app.world_mut(), march, Some(Commander { side: 0 }));
        (app, army)
    }

    /// The playtest's choke: an army through a pass, watched for heading
    /// flips, stalls and give-ups the whole way and while it settles after.
    #[test]
    fn an_army_walks_a_pass_without_jitter_or_giving_up() {
        let (from, to, way) = pass(320.0);
        let (mut app, _) = through_a_pass(from, to, way);
        let mut jitter = crate::jitter::Jitter::default();
        for _ in 0..3600 {
            tick_and_jostle(&mut app, 1);
            walk_banners(app.world_mut(), 1.0 / 30.0);
            jitter.watch(app.world_mut());
            if banner(app.world_mut()).is_none() {
                break;
            }
        }
        for _ in 0..300 {
            tick_and_jostle(&mut app, 1);
            jitter.watch(app.world_mut());
        }
        println!("{}", jitter.summary());
        assert_eq!(jitter.give_ups(), 0, "{}", jitter.summary());
        let flips = jitter.flips() as f32 / jitter.minutes();
        assert!(flips < 6.0, "{flips} flips a soldier-minute");
    }

    #[test]
    fn six_squads_march_through_a_real_pass_and_come_out_formed() {
        let (from, to, way) = pass(320.0);
        let (mut app, army) = through_a_pass(from, to, way);
        let mut narrowed = false;
        for _ in 0..3600 {
            tick_and_jostle(&mut app, 1);
            walk_banners(app.world_mut(), 1.0 / 30.0);
            match banner(app.world_mut()) {
                Some(banner) => narrowed |= banner.walks == array::Shape::Column,
                None => break,
            }
        }
        assert!(narrowed, "it never went through as a column");
        assert_eq!(banner(app.world_mut()), None, "it never arrived");
        // Where each was sent, as a soldier there stands: the march itself,
        // and not how the crowd settles it after.
        let posts: Vec<Vec2> = army.iter().map(|who| post(app.world(), *who)).collect();
        for (nth, one) in posts.iter().enumerate() {
            for other in &posts[nth + 1..] {
                assert!(
                    one.distance(*other) >= array::drilled().file - 0.01,
                    "two bodies were sent to {one}"
                );
            }
        }
        let mut points: Vec<f32> = (0..array::squads())
            .map(|squad| {
                let ranks = army
                    .iter()
                    .filter(|who| app.world().get::<Soldier>(**who).unwrap().squad == squad);
                let middle = middle_of(ranks.map(|who| post(app.world(), *who))).unwrap();
                (middle - to).dot(way.perp())
            })
            .collect();
        points.sort_by(f32::total_cmp);
        for pair in points.windows(2) {
            assert!(
                pair[1] - pair[0] > array::lining().across / 2.0,
                "it came out a column: {points:?}"
            );
        }
        // Then where each stands once the crowd has let it: at its place, by
        // less than half a file, and none given up on it short.
        tick_and_jostle(&mut app, 300);
        for (who, place) in army.iter().zip(&posts) {
            let stands = at(&app, *who);
            let headway = app.world().get::<Headway>(*who).unwrap();
            assert_eq!(
                headway.gave_up_on(),
                None,
                "it gave up at {stands} on {place}"
            );
            assert!(
                stands.distance(*place) < array::drilled().file / 2.0,
                "it stood at {stands} for {place}"
            );
        }
    }

    #[test]
    fn a_fighting_body_does_not_hold_a_march() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        let ours = soldier(&mut world, 0, 1, here);
        let busy = soldier(
            &mut world,
            0,
            1,
            here + Vec2::new(0.0, array::drilled().file),
        );
        world.entity_mut(busy).insert(Rank(1));
        let to = here + Vec2::new(600.0, 0.0);
        set_off(
            &mut world,
            March {
                squads: vec![1],
                to,
                ..march()
            },
            Some(side),
        );
        world.get_mut::<Conduct>(busy).unwrap().goal = Goal::Fight(ours);
        world.get_mut::<Position>(busy).unwrap().0 = here - Vec2::new(400.0, 0.0);
        let start = banner(&mut world).unwrap().at;
        walk_banners(&mut world, 1.0);
        assert_ne!(banner(&mut world).unwrap().at, start);
    }

    /// Where each body of two sides' armies is posted after each walk of the
    /// marches `orders` raises, one body a squad in a fight and side 1's first
    /// squad left behind.
    fn posts_under(orders: &[(u8, Vec<u8>)]) -> Vec<(u8, u8, Vec<Vec2>)> {
        let mut world = World::new();
        let mut bodies = Vec::new();
        for side in [0_u8, 1] {
            for squad in 0..3_u8 {
                let at = field()
                    + Vec2::new(
                        f32::from(side) * 300.0,
                        f32::from(squad) * array::lining().across,
                    );
                let led = regiment(&mut world, side, squad, at);
                for rank in 0..3 {
                    let at = at + Vec2::Y * f32::from(rank) * array::drilled().file;
                    let body = enrolled(&mut world, led, rank, at);
                    bodies.push((side, squad, rank, body));
                }
            }
        }
        for (side, squads) in orders {
            let march = March {
                squads: squads.clone(),
                to: field() + Vec2::new(0.0, 600.0 + 200.0 * f32::from(*side)),
                ..march()
            };
            set_off(&mut world, march, Some(Commander { side: *side }));
        }
        for &(side, squad, rank, body) in &bodies {
            if rank == 2 {
                world.get_mut::<Conduct>(body).unwrap().goal = Goal::Fight(body);
            }
            if (side, squad) == (1, 0) {
                world.get_mut::<Position>(body).unwrap().0 -= Vec2::Y * 2000.0;
            }
        }
        let mut posts = vec![Vec::new(); bodies.len()];
        let past = array::marching().waits + 1.0;
        for seconds in [1.0, 1.0, past, past, past] {
            walk_banners(&mut world, seconds);
            for (posts, (.., body)) in posts.iter_mut().zip(&bodies) {
                posts.push(post(&world, *body));
            }
        }
        bodies
            .iter()
            .zip(posts)
            .map(|(&(side, squad, ..), posts)| (side, squad, posts))
            .collect()
    }

    #[test]
    fn banners_walked_together_move_each_soldier_as_its_own_would_alone() {
        let orders = [(0, vec![0, 1]), (0, vec![2]), (1, vec![2, 0])];
        let unled = posts_under(&[]);
        let alone: Vec<_> = orders
            .iter()
            .map(|order| posts_under(std::slice::from_ref(order)))
            .collect();
        let together = posts_under(&orders);
        for (nth, body) in together.iter().enumerate() {
            let (side, squad, _) = *body;
            let mut led = false;
            for ((by, squads), alone) in orders.iter().zip(&alone) {
                if *by == side && squads.contains(&squad) {
                    led = true;
                    assert_eq!(*body, alone[nth]);
                    let posts = &body.2;
                    assert_ne!(posts.first(), posts.last(), "{side}/{squad} was not walked");
                } else {
                    assert_eq!(alone[nth], unled[nth], "another's march moved it");
                }
            }
            if !led {
                assert_eq!(*body, unled[nth], "{side}/{squad} has no banner");
            }
        }
    }

    #[test]
    fn a_roll_holds_every_soldier_of_its_side_and_squad_once() {
        let mut world = World::new();
        let mut bodies = Vec::new();
        for side in [0, 1] {
            for squad in [0, 0, 1, 2] {
                let body = soldier(&mut world, side, squad, Vec2::ZERO);
                bodies.push((side, squad, body));
            }
        }
        for &(side, squad, body) in &bodies {
            if (side, squad) == (1, 2) {
                world.entity_mut(body).insert(Fallen::now());
            }
        }
        let (_, _, one_of_two) = bodies[0];
        world.entity_mut(one_of_two).insert(Fallen::now());
        let rolls = world
            .run_system_once(|army: Query<(Entity, &Soldier, Has<Fallen>)>| rolls(&army))
            .unwrap();
        assert_eq!(rolls.len(), 6);
        for (&(side, squad), roll) in &rolls {
            let mut scanned: Vec<Entity> = bodies
                .iter()
                .filter(|(one, two, _)| (*one, *two) == (side, squad))
                .map(|(.., body)| *body)
                .collect();
            let mut held = roll.bodies.clone();
            held.sort_unstable();
            scanned.sort_unstable();
            assert_eq!(held, scanned);
            assert_eq!(roll.living, (side, squad) != (1, 2));
        }
    }

    #[test]
    fn a_squad_told_something_else_leaves_its_march_and_an_empty_one_goes() {
        let side = 0;
        let here = field();
        let mut world = World::new();
        regiment(&mut world, side, 0, here);
        regiment(&mut world, side, 1, here);
        soldier(&mut world, side, 0, here);
        soldier(&mut world, side, 1, here + Vec2::Y * 120.0);
        let to = here + Vec2::new(600.0, 0.0);
        set_off(
            &mut world,
            March {
                squads: vec![0, 1],
                to,
                ..march()
            },
            Some(Commander { side }),
        );
        let hold = |squads: Vec<u8>| WarOrder {
            squads,
            word: WarWord::Hold,
        };
        said(&mut world, hold(vec![0]), side);
        let left: Vec<u8> = banner(&mut world)
            .unwrap()
            .squads
            .iter()
            .map(|one| one.0)
            .collect();
        assert_eq!(left, vec![1]);
        let stance = WarOrder {
            squads: vec![1],
            word: WarWord::Stance(SquadStance::Defensive),
        };
        said(&mut world, stance, side);
        assert!(banner(&mut world).is_some(), "a stance broke the march");
        said(&mut world, hold(vec![1]), side);
        assert_eq!(banner(&mut world), None);
    }

    #[test]
    fn an_army_crossing_open_ground_keeps_its_shape_on_the_way() {
        let mut app = crowded();
        app.add_systems(
            FixedUpdate,
            (|world: &mut World| {
                walk_banners(world, 1.0 / 30.0);
            })
            .before(NavSet::Decide),
        );
        let here = field();
        let army = army_of(&mut app, 0, here, 3);
        let to = here + Vec2::new(-420.0, 0.0);
        let march = March {
            squads: vec![0, 1, 2],
            to,
            ..march()
        };
        set_off(app.world_mut(), march, Some(Commander { side: 0 }));
        let rule = array::marching();
        let spread = |app: &App| {
            let xs = army.iter().map(|who| at(app, *who).x);
            let (low, high) = xs.fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
            high - low
        };
        let mut widest: f32 = 0.0;
        for _ in 0..1800 {
            tick_and_jostle(&mut app, 1);
            widest = widest.max(spread(&app));
            if banner(app.world_mut()).is_none() {
                break;
            }
        }
        assert_eq!(banner(app.world_mut()), None, "it never arrived");
        assert!(
            widest <= rule.near * 4.0,
            "the army strung out {widest} along its way"
        );
        tick_and_jostle(&mut app, 300);
        for who in &army {
            assert!(
                at(&app, *who).distance(to) < 200.0,
                "{} was left behind",
                at(&app, *who)
            );
        }
    }

    #[test]
    fn a_queued_march_goes_on_from_the_first_goal_and_a_plain_one_clears_the_queue() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        let led = regiment(&mut world, 0, 1, here);
        let ours = soldier(&mut world, 0, 1, here);
        let first = here + Vec2::new(400.0, 0.0);
        let second = first + Vec2::new(0.0, 300.0);
        let to = |to: Vec2, queued| March {
            squads: vec![1],
            to,
            queued,
            ..march()
        };
        set_off(&mut world, to(first, false), Some(side));
        set_off(&mut world, to(second, true), Some(side));
        assert_eq!(banner(&mut world).unwrap().then.len(), 1);

        let past = array::marching().waits + 1.0;
        world.get_mut::<Position>(ours).unwrap().0 = here - Vec2::new(900.0, 0.0);
        walk_banners(&mut world, past);
        let on = banner(&mut world).expect("it stopped at the first goal");
        assert_eq!(on.goal, second);
        assert_eq!(on.facing, Vec2::Y, "it did not turn for the next march");
        assert!(world.get::<Regiment>(led).unwrap().anchor.distance(second) < 1.0);
        walk_banners(&mut world, past);
        assert_eq!(banner(&mut world), None);
        assert_eq!(post(&world, ours), second);

        set_off(&mut world, to(first, false), Some(side));
        set_off(&mut world, to(second, true), Some(side));
        set_off(&mut world, to(here, false), Some(side));
        world.flush();
        let plain = banner(&mut world).unwrap();
        assert_eq!((plain.goal, plain.then.len()), (here, 0));
    }

    #[test]
    fn a_squads_road_is_every_march_its_banner_holds_and_nobody_elses() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        regiment(&mut world, 0, 1, here);
        soldier(&mut world, 0, 1, here);
        let first = here + Vec2::new(400.0, 0.0);
        let second = first + Vec2::new(0.0, 300.0);
        let to = |to: Vec2, queued| March {
            squads: vec![1],
            to,
            queued,
            ..march()
        };
        set_off(&mut world, to(first, false), Some(side));
        set_off(&mut world, to(second, true), Some(side));
        let on = banner(&mut world).unwrap();
        let road = on.road(0, 1).unwrap();
        let [RoadStop::At(one), RoadStop::At(other)] = road[..] else {
            panic!("{road:?}");
        };
        assert!(one.distance(first) < 1.0, "{road:?}");
        assert!(other.distance(second) < 1.0, "{road:?}");
        assert_eq!(on.road(0, 2), None);
        assert_eq!(on.road(1, 1), None, "the other side was told a road");
    }

    #[test]
    fn a_march_told_which_way_to_face_stands_so_however_far_it_went() {
        let side = Commander { side: 0 };
        let here = field();
        for far in [60.0, 600.0] {
            let mut world = World::new();
            let led = [0, 1].map(|squad| regiment(&mut world, 0, squad, here));
            let bodies = [0, 1].map(|squad| {
                let at = here + Vec2::Y * (f32::from(squad) - 0.5) * array::lining().across;
                soldier(&mut world, 0, squad, at)
            });
            let order = March {
                squads: vec![0, 1],
                to: here + Vec2::X * far,
                facing: Some(Vec2::Y),
                ..march()
            };
            ordered(&mut world, order, Some(side));
            for one in led {
                assert_eq!(world.get::<Regiment>(one).unwrap().facing, Vec2::Y, "{far}");
            }
            let [one, other] = bodies.map(|body| post(&world, body));
            assert!(
                (one.x - other.x).abs() > array::lining().across / 2.0,
                "{far}: {one} and {other} do not stand across the way they face"
            );
        }
    }

    #[test]
    fn a_way_to_face_that_is_no_way_is_dropped() {
        for facing in [Vec2::ZERO, Vec2::NAN, Vec2::splat(f32::INFINITY)] {
            let order = March {
                squads: vec![0],
                to: field(),
                facing: Some(facing),
                ..march()
            };
            assert_eq!(heard(order, field()).unwrap().facing, None, "{facing}");
        }
        let order = March {
            squads: vec![0],
            to: field(),
            facing: Some(Vec2::new(0.0, -3.0)),
            ..march()
        };
        assert_eq!(heard(order, field()).unwrap().facing, Some(Vec2::NEG_Y));
    }

    #[test]
    fn a_queued_march_for_part_of_one_parts_it_and_the_rest_go_on() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        for squad in [0, 1] {
            regiment(&mut world, 0, squad, here);
            soldier(
                &mut world,
                0,
                squad,
                here + Vec2::Y * f32::from(squad) * 100.0,
            );
        }
        let first = here + Vec2::new(600.0, 0.0);
        let second = first + Vec2::new(0.0, 300.0);
        let to = |squads: Vec<u8>, to: Vec2, queued| March {
            squads,
            to,
            queued,
            ..march()
        };
        set_off(&mut world, to(vec![0, 1], first, false), Some(side));
        set_off(&mut world, to(vec![1], second, true), Some(side));
        world.flush();
        let mut banners = world.query::<&Banner>();
        let mut raised: Vec<Banner> = banners.iter(&world).cloned().collect();
        raised.sort_by_key(|one| one.squads[0].0);
        let [rest, part] = raised.as_slice() else {
            panic!("{} marches, not two", raised.len());
        };
        assert_eq!(rest.squads.iter().map(|one| one.0).collect::<Vec<_>>(), [0]);
        assert_eq!(part.squads.iter().map(|one| one.0).collect::<Vec<_>>(), [1]);
        assert_eq!((rest.goal, rest.then.len()), (first, 0));
        assert_eq!(part.goal, first, "the part did not keep its march");
        assert_eq!(
            part.then.iter().map(|leg| leg.goal).collect::<Vec<_>>(),
            [second]
        );
    }

    #[test]
    fn a_squad_falls_in_under_the_march_of_the_one_it_is_told_to() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        for squad in [0, 1, 2] {
            regiment(&mut world, 0, squad, here);
            soldier(
                &mut world,
                0,
                squad,
                here + Vec2::Y * f32::from(squad) * 100.0,
            );
        }
        let first = here + Vec2::new(600.0, 0.0);
        set_off(
            &mut world,
            March {
                squads: vec![0, 1],
                to: first,
                ..march()
            },
            Some(side),
        );
        let fall_in = WarOrder {
            squads: vec![2, 0],
            word: WarWord::FallIn(0),
        };
        said(&mut world, fall_in, 0);
        world.flush();
        let joined = banner(&mut world).expect("the march went");
        let mut squads: Vec<u8> = joined.squads.iter().map(|one| one.0).collect();
        squads.sort_unstable();
        assert_eq!(squads, [0, 1, 2]);
        assert_eq!(joined.count, 3);
        let mut places: Vec<usize> = joined.squads.iter().map(|one| one.1).collect();
        places.sort_unstable();
        assert_eq!(places, [0, 1, 2], "two squads were dealt one place");
        assert_eq!(joined.goal, first);
    }

    #[test]
    fn a_squad_falls_in_beside_one_that_stands() {
        let here = field();
        let mut world = World::new();
        let stands = regiment(&mut world, 0, 0, here);
        regiment(&mut world, 0, 1, here);
        soldier(&mut world, 0, 0, here);
        let comer = soldier(&mut world, 0, 1, here + Vec2::new(-40.0, 60.0));
        let fall_in = WarOrder {
            squads: vec![1],
            word: WarWord::FallIn(0),
        };
        said(&mut world, fall_in, 0);
        world.flush();
        let stood = banner(&mut world).expect("a short way stood no banner");
        assert_eq!(stood.at, stood.goal, "a short way walked its point");
        let facing = world.get::<Regiment>(stands).unwrap().facing;
        let gap = post(&world, comer) - here;
        assert!(
            gap.dot(facing).abs() < array::drilled().file * 2.0,
            "it stood in front of or behind it: {gap}"
        );
        assert!(
            gap.length() < array::lining().across * 1.5,
            "it stood off: {gap}"
        );
    }

    #[test]
    fn a_fall_in_from_the_other_side_moves_none_of_ours() {
        let here = field();
        let mut world = World::new();
        for squad in [0, 1] {
            regiment(&mut world, 0, squad, here);
            soldier(
                &mut world,
                0,
                squad,
                here + Vec2::Y * f32::from(squad) * 100.0,
            );
        }
        let theirs = here + Vec2::new(0.0, 900.0);
        regiment(&mut world, 1, 2, theirs);
        soldier(&mut world, 1, 2, theirs);
        set_off(
            &mut world,
            March {
                squads: vec![0],
                to: here + Vec2::new(600.0, 0.0),
                ..march()
            },
            Some(Commander { side: 0 }),
        );
        world.flush();
        let ours = |world: &mut World| {
            let mut banners = world.query::<&Banner>();
            let banners: Vec<Banner> = banners
                .iter(world)
                .filter(|one| one.side == 0)
                .cloned()
                .collect();
            let mut regiments = world.query::<&Regiment>();
            let mut regiments: Vec<Regiment> = regiments
                .iter(world)
                .filter(|one| one.side == 0)
                .copied()
                .collect();
            regiments.sort_by_key(|one| one.squad);
            let mut soldiers = world.query::<(&Soldier, &Posted, &Conduct, &Position)>();
            let mut soldiers: Vec<(u8, Vec2, Goal, Vec2)> = soldiers
                .iter(world)
                .filter(|(soldier, ..)| soldier.side == 0)
                .map(|(soldier, posted, conduct, at)| {
                    (soldier.squad, posted.0.post.at, conduct.goal, at.0)
                })
                .collect();
            soldiers.sort_by_key(|one| one.0);
            (banners, regiments, soldiers)
        };
        let before = ours(&mut world);
        assert_eq!(before.0.len(), 1, "our march never went");
        for (squads, with) in [(vec![2], 0), (vec![2], 1), (vec![0, 1], 2), (vec![1], 0)] {
            let fall_in = WarOrder {
                squads: squads.clone(),
                word: WarWord::FallIn(with),
            };
            said(&mut world, fall_in, 1);
            world.flush();
            assert_eq!(
                ours(&mut world),
                before,
                "their {squads:?} falling in on {with} moved ours"
            );
        }
    }

    #[test]
    fn falling_in_on_a_squad_there_is_not_is_refused() {
        let order = WarOrder {
            squads: vec![1],
            word: WarWord::FallIn(array::squads()),
        };
        assert_eq!(word_heard(order), None);
    }

    #[test]
    fn a_march_that_engages_stops_for_a_foe_in_sight_and_goes_on_once_it_is_gone() {
        let side = 0;
        let here = field();
        let mut world = World::new();
        let ours = regiment(&mut world, side, 0, here);
        let body = enrolled(&mut world, ours, 0, here);
        let to = here + Vec2::new(900.0, 0.0);
        let order = March {
            squads: vec![0],
            to,
            engages: true,
            ..march()
        };
        set_off(&mut world, order, Some(Commander { side }));
        let end = world.get::<Regiment>(ours).unwrap().anchor;
        let far = here + Vec2::X * 700.0;
        let theirs = regiment(&mut world, 1, 2, far);
        let foe = enrolled(&mut world, theirs, 0, far);
        world.run_system_once(meet).unwrap();
        assert!(
            !banner(&mut world).unwrap().halted,
            "a foe out of sight stopped it"
        );

        let near = here + Vec2::X * (array::sighting().reach - 60.0);
        world.get_mut::<Position>(foe).unwrap().0 = near;
        world.run_system_once(meet).unwrap();
        assert!(banner(&mut world).unwrap().halted);
        assert_eq!(word(&world, ours), Word::Attack(2));
        let goal = world.get::<Conduct>(body).unwrap().goal;
        assert!(!matches!(goal, Goal::March(_)), "it marched on past");
        let at = banner(&mut world).unwrap().at;
        walk_banners(&mut world, 5.0);
        assert_eq!(
            banner(&mut world).unwrap().at,
            at,
            "it walked on through the fight"
        );

        world.despawn(foe);
        world.run_system_once(meet).unwrap();
        assert!(!banner(&mut world).unwrap().halted, "it never went on");
        assert_eq!(word(&world, ours), Word::Stand);
        let anchor = world.get::<Regiment>(ours).unwrap().anchor;
        assert!(anchor.distance(end) < 0.01, "it forgot where it was going");
    }

    #[test]
    fn a_plain_march_does_not_stop_for_a_foe_in_sight() {
        let side = 0;
        let here = field();
        let mut world = World::new();
        let ours = regiment(&mut world, side, 0, here);
        enrolled(&mut world, ours, 0, here);
        let order = March {
            squads: vec![0],
            to: here + Vec2::new(900.0, 0.0),
            ..march()
        };
        set_off(&mut world, order, Some(Commander { side }));
        let theirs = regiment(&mut world, 1, 2, here + Vec2::X * 100.0);
        enrolled(&mut world, theirs, 0, here + Vec2::X * 100.0);
        world.run_system_once(meet).unwrap();
        assert!(!banner(&mut world).unwrap().halted);
        assert_eq!(word(&world, ours), Word::Stand);
    }

    #[test]
    fn a_stop_ends_a_march_where_it_has_got_to_and_keeps_the_stance() {
        let side = 0;
        let here = field();
        let mut world = World::new();
        let ours = regiment(&mut world, side, 0, here);
        enrolled(&mut world, ours, 0, here);
        let order = March {
            squads: vec![0],
            to: here + Vec2::new(600.0, 0.0),
            ..march()
        };
        set_off(&mut world, order, Some(Commander { side }));
        let stop = WarOrder {
            squads: vec![0],
            word: WarWord::Stop,
        };
        said(&mut world, stop, side);
        assert_eq!(banner(&mut world), None);
        assert_eq!(word(&world, ours), Word::Stand, "a stop held ground");
        let anchor = world.get::<Regiment>(ours).unwrap().anchor;
        assert!(
            anchor.distance(here) < array::drilled().file,
            "it stood at {anchor}"
        );
    }

    /// Squad 0 of a side told to march and then, queued, at the enemy's squad
    /// 2, and the enemy's body.
    fn marching_on_a_foe() -> (World, Entity, Entity, Entity, Vec2) {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        let ours = regiment(&mut world, 0, 0, here);
        let body = enrolled(&mut world, ours, 0, here);
        let far = here + Vec2::new(900.0, 300.0);
        let theirs = regiment(&mut world, 1, 2, far);
        let foe = enrolled(&mut world, theirs, 0, far);
        let first = here + Vec2::new(400.0, 0.0);
        let to = March {
            squads: vec![0],
            to: first,
            ..march()
        };
        set_off(&mut world, to, Some(side));
        set_off(&mut world, at_foe(2), Some(side));
        (world, ours, body, foe, first)
    }

    /// Squad 0 told to go at the enemy's `foe` after what it is on.
    fn at_foe(foe: u8) -> March {
        March {
            squads: vec![0],
            queued: true,
            foe: Some(foe),
            ..march()
        }
    }

    /// The squad's bodies stood where its march ends, and the march walked.
    fn walked_to(world: &mut World, body: Entity, at: Vec2) {
        world.get_mut::<Position>(body).unwrap().0 = at;
        walk_banners(world, 60.0);
    }

    #[test]
    fn a_queued_attack_waits_for_the_march_and_what_follows_it_for_the_foe() {
        let side = Commander { side: 0 };
        let (mut world, ours, body, foe, first) = marching_on_a_foe();
        let last = first + Vec2::new(0.0, 500.0);
        let after = March {
            squads: vec![0],
            to: last,
            queued: true,
            ..march()
        };
        set_off(&mut world, after, Some(side));
        assert_eq!(
            word(&world, ours),
            Word::Stand,
            "it went at the foe at once"
        );
        let on = banner(&mut world).unwrap();
        let road = on.road(0, 0).unwrap();
        assert_eq!((on.goal, road.len()), (first, 3));
        assert_eq!(road[1], RoadStop::Foe(2));

        walked_to(&mut world, body, first);
        assert_eq!(word(&world, ours), Word::Attack(2));
        let goal = world.get::<Conduct>(body).unwrap().goal;
        assert!(!matches!(goal, Goal::March(_)), "it marched on");
        let regiment = *world.get::<Regiment>(ours).unwrap();
        let on = banner(&mut world).unwrap();
        assert_eq!(doing(&regiment, Some(&on)), SquadDoing::Attack(2));

        look(&mut world);
        walk_banners(&mut world, 60.0);
        assert_eq!(
            word(&world, ours),
            Word::Attack(2),
            "it left a foe standing"
        );

        world.despawn(foe);
        look(&mut world);
        world.get_mut::<Conduct>(body).unwrap().goal = Goal::Fight(ours);
        walk_banners(&mut world, 0.1);
        let on = banner(&mut world).expect("it forgot the march after its attack");
        assert_eq!((on.goal, on.foe), (last, None));
        assert!(on.at.distance(first) < array::drilled().file, "{}", on.at);
        assert_eq!(word(&world, ours), Word::Stand);
        let goal = world.get::<Conduct>(body).unwrap().goal;
        assert!(matches!(goal, Goal::March(_)), "it was left in its fight");
    }

    #[test]
    fn a_queued_attack_with_nothing_after_it_ends_with_its_foe() {
        let (mut world, ours, body, foe, first) = marching_on_a_foe();
        walked_to(&mut world, body, first);
        world.despawn(foe);
        look(&mut world);
        walk_banners(&mut world, 0.1);
        assert_eq!(banner(&mut world), None);
        assert_eq!(word(&world, ours), Word::Stand);
    }

    #[test]
    fn a_word_to_a_squad_at_its_queued_foe_drops_the_rest() {
        let (mut world, ours, body, _, first) = marching_on_a_foe();
        walked_to(&mut world, body, first);
        let hold = WarOrder {
            squads: vec![0],
            word: WarWord::Hold,
        };
        said(&mut world, hold, 0);
        world.flush();
        assert_eq!(banner(&mut world), None);
        assert_eq!(word(&world, ours), Word::Hold);
    }

    #[test]
    fn a_queued_attack_goes_after_the_attack_under_way() {
        let side = Commander { side: 0 };
        let (mut world, ours, theirs) = two_squads(600.0);
        set_off(&mut world, at_foe(0), Some(side));
        assert_eq!(
            word(&world, ours),
            Word::Attack(0),
            "on nothing, it goes at once"
        );
        assert_eq!(banner(&mut world), None);
        let general = array::number_of(0);
        set_off(&mut world, at_foe(general), Some(side));
        look(&mut world);
        walk_banners(&mut world, 0.1);
        assert_eq!(word(&world, ours), Word::Attack(0), "it left the first");

        let mut bodies = world.query::<(Entity, &MemberOf)>();
        let fallen = bodies
            .iter(&world)
            .find(|(_, member)| member.0 == theirs)
            .map(|(body, _)| body);
        world.despawn(fallen.unwrap());
        look(&mut world);
        walk_banners(&mut world, 0.1);
        assert_eq!(word(&world, ours), Word::Attack(general));
    }

    /// Two squads on one march with a way home, as a side with two squads of
    /// outriders sends them.
    fn outriders_out() -> (World, u8, u8) {
        let (one, other) = (0, 1);
        let here = field();
        let mut world = World::new();
        for squad in [one, other] {
            let led = regiment(&mut world, 0, squad, here);
            enrolled(&mut world, led, 0, here);
        }
        let out = March {
            squads: vec![one, other],
            to: here + Vec2::X * 1200.0,
            ..march()
        };
        set_off(&mut world, out, Some(Commander { side: 0 }));
        let mut banners = world.query::<&mut Banner>();
        banners.single_mut(&mut world).unwrap().home = Some(here);
        (world, one, other)
    }

    /// The banner `squad` of side 0 is under.
    fn banner_of(world: &mut World, squad: u8) -> Banner {
        let mut banners = world.query::<&Banner>();
        banners
            .iter(world)
            .find(|banner| banner.leads(0, squad).is_some())
            .cloned()
            .unwrap()
    }

    #[test]
    fn only_the_outriders_told_to_attack_forget_to_turn_home() {
        let (mut world, one, other) = outriders_out();
        let at = March {
            squads: vec![one],
            ..at_foe(2)
        };
        set_off(&mut world, at, Some(Commander { side: 0 }));
        let (told, rest) = (banner_of(&mut world, one), banner_of(&mut world, other));
        assert_eq!((told.home, told.then.len()), (None, 1));
        assert!(rest.home.is_some(), "the rest would ride into the enemy");
        assert!(rest.then.is_empty());
    }

    #[test]
    fn an_attack_a_full_queue_drops_leaves_outriders_turning_home() {
        let (mut world, one, other) = outriders_out();
        let side = Commander { side: 0 };
        let both = vec![one, other];
        for _ in 0..array::marching().queue {
            let on = March {
                squads: both.clone(),
                to: field() + Vec2::Y * 900.0,
                queued: true,
                ..march()
            };
            set_off(&mut world, on, Some(side));
        }
        for squads in [both, vec![one]] {
            let at = March {
                squads,
                ..at_foe(2)
            };
            set_off(&mut world, at, Some(side));
            for squad in [one, other] {
                let on = banner_of(&mut world, squad);
                assert!(on.then.iter().all(|leg| leg.foe.is_none()));
                assert!(on.home.is_some(), "squad {squad} lost its way home");
            }
        }
    }

    /// What a squad may be at when a queued order comes.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum At {
        Nothing,
        Holding,
        March,
        MarchWithMore,
        Attack,
        AttackWithMore,
        Patrol,
        RidingOut,
    }

    const EVERY: [At; 8] = [
        At::Nothing,
        At::Holding,
        At::March,
        At::MarchWithMore,
        At::Attack,
        At::AttackWithMore,
        At::Patrol,
        At::RidingOut,
    ];

    /// Puts `squads` of side 0 at `at`, as orders do.
    fn put(world: &mut World, squads: &[u8], at: At) {
        let side = Commander { side: 0 };
        let to = |to: Vec2, queued| March {
            squads: squads.to_vec(),
            to: field() + to,
            queued,
            ..march()
        };
        let word = |word| WarOrder {
            squads: squads.to_vec(),
            word,
        };
        match at {
            At::Nothing => {}
            At::Holding => said(world, word(WarWord::Hold), 0),
            At::March | At::MarchWithMore | At::RidingOut => {
                set_off(world, to(Vec2::X * 700.0, false), Some(side));
            }
            At::Attack | At::AttackWithMore => said(world, word(WarWord::Attack(2)), 0),
            At::Patrol => {
                let beat = mmorpg_net::dim2::Beat {
                    squads: squads.to_vec(),
                    stops: [Vec2::ZERO, Vec2::X * 300.0, Vec2::splat(300.0)]
                        .map(|stop| field() + stop)
                        .to_vec(),
                    kind: mmorpg_net::dim2::BeatKind::Patrol,
                    outposts: Vec::new(),
                };
                world
                    .run_system_once(
                        move |mut soldiers: Query<Ranks>,
                              mut regiments: Query<Commanded>,
                              mut banners: Query<(Entity, &mut Banner)>,
                              mut commands: Commands| {
                            beats::walk(
                                &beat,
                                0,
                                &[],
                                &mut soldiers,
                                &mut regiments,
                                &mut banners,
                                &mut commands,
                            );
                        },
                    )
                    .unwrap();
            }
        }
        world.flush();
        if matches!(at, At::MarchWithMore | At::AttackWithMore) {
            set_off(world, to(Vec2::Y * 700.0, true), Some(side));
            world.flush();
        }
        if at == At::RidingOut {
            let mut banners = world.query::<&mut Banner>();
            for mut banner in banners.iter_mut(world) {
                if banner.leads(0, squads[0]).is_some() {
                    banner.home = Some(field());
                }
            }
        }
    }

    /// `squad`'s word and banner.
    fn stands(world: &mut World, squad: u8) -> (Word, Option<Banner>) {
        let mut regiments = world.query::<&Regiment>();
        let word = regiments
            .iter(world)
            .find(|one| (one.side, one.squad) == (0, squad))
            .unwrap()
            .word;
        let mut banners = world.query::<&Banner>();
        let mut over = banners
            .iter(world)
            .filter(|banner| banner.leads(0, squad).is_some());
        let banner = over.next().cloned();
        assert!(over.next().is_none(), "squad {squad} is under two banners");
        (word, banner)
    }

    #[test]
    fn a_queued_order_for_any_mix_of_squads_only_adds() {
        // Squads 0 and 1 are named: apart, together, or 0 with one that is not.
        let shared: [&[&[u8]]; 3] = [&[&[0], &[1], &[2]], &[&[0, 1], &[2]], &[&[0, 2], &[1]]];
        for (first, second) in EVERY
            .into_iter()
            .flat_map(|first| EVERY.map(|second| (first, second)))
        {
            for (groups, foe) in shared
                .into_iter()
                .flat_map(|groups| [None, Some(3)].map(|foe| (groups, foe)))
            {
                let case = format!("{first:?} and {second:?} in {groups:?}, foe {foe:?}");
                let mut world = World::new();
                for squad in 0..3 {
                    let at = field() + Vec2::Y * f32::from(squad) * 100.0;
                    let led = regiment(&mut world, 0, squad, at);
                    enrolled(&mut world, led, 0, at);
                }
                for (squads, at) in groups.iter().zip([first, second, At::MarchWithMore]) {
                    put(&mut world, squads, at);
                }
                let before = [0, 1, 2].map(|squad| stands(&mut world, squad));
                let order = March {
                    squads: vec![0, 1],
                    to: field() - Vec2::X * 900.0,
                    queued: true,
                    foe,
                    ..march()
                };
                set_off(&mut world, order, Some(Commander { side: 0 }));
                world.flush();
                for (squad, (word, banner)) in (0..).zip(before) {
                    let (told, on) = stands(&mut world, squad);
                    let named = squad < 2;
                    let case = format!("squad {squad}: {case}");
                    if named && banner.is_none() && !matches!(word, Word::Attack(_)) {
                        match foe {
                            Some(foe) => assert_eq!(told, Word::Attack(foe), "{case}"),
                            None => assert!(on.unwrap().then.is_empty(), "{case}"),
                        }
                        continue;
                    }
                    assert_eq!(told, word, "{case}");
                    if !named && banner.is_none() {
                        assert_eq!(on, None, "{case}");
                        continue;
                    }
                    let on = on.unwrap_or_else(|| panic!("{case}: it lost its banner"));
                    let held = banner.as_ref().map_or(&[][..], |banner| &banner.then);
                    assert_eq!(on.then[..held.len()], *held, "{case}");
                    let added = &on.then[held.len()..];
                    assert_eq!(added.len(), usize::from(named), "{case}");
                    assert!(added.iter().all(|leg| leg.foe == foe), "{case}");
                    let Some(banner) = banner else {
                        assert_eq!(Word::Attack(on.foe.unwrap()), word, "{case}");
                        continue;
                    };
                    assert_eq!((on.goal, on.foe), (banner.goal, banner.foe), "{case}");
                    assert_eq!(on.round, banner.round, "{case}");
                    let home = banner.home.filter(|_| !named || foe.is_none());
                    assert_eq!(on.home, home, "{case}");
                }
            }
        }
    }

    #[test]
    fn squads_that_come_to_a_queued_goal_apart_stand_side_by_side_there() {
        for shape in [
            array::Shape::Line,
            array::Shape::Column,
            array::Shape::Wedge,
        ] {
            let mut world = World::new();
            for squad in 0..3 {
                let at = field() + Vec2::Y * f32::from(squad) * 100.0;
                let led = regiment(&mut world, 0, squad, at);
                enrolled(&mut world, led, 0, at);
            }
            put(&mut world, &[0], At::March);
            put(&mut world, &[1], At::Attack);
            let order = March {
                squads: vec![0, 1, 2],
                to: field() - Vec2::X * 900.0,
                queued: true,
                shape,
                ..march()
            };
            set_off(&mut world, order, Some(Commander { side: 0 }));
            world.flush();
            let ends = [0, 1, 2].map(|squad| {
                let on = stands(&mut world, squad).1.unwrap();
                on.then.last().map_or(on.goal, |leg| leg.goal)
            });
            for (one, other) in [(0, 1), (1, 2), (0, 2)] {
                let apart = ends[one].distance(ends[other]);
                assert!(
                    apart > array::drilled().file,
                    "{shape:?}: {one} and {other} end {apart} apart"
                );
            }
        }
    }

    #[test]
    fn an_attack_on_nobody_there_is_not_heard_as_a_march() {
        let nobody = array::number_of(array::generals());
        assert_eq!(heard(at_foe(nobody), field()), None);
        assert!(heard(at_foe(nobody - 1), field()).is_some());
    }

    #[test]
    fn a_queue_holds_only_so_many_marches() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        soldier(&mut world, 0, 1, here);
        let far = |n: usize| here + Vec2::new(200.0 + n as f32 * 50.0, 0.0);
        let to = |to: Vec2, queued| March {
            squads: vec![1],
            to,
            queued,
            ..march()
        };
        set_off(&mut world, to(far(0), false), Some(side));
        let most = array::marching().queue;
        for n in 1..=most + 3 {
            set_off(&mut world, to(far(n), true), Some(side));
        }
        assert_eq!(banner(&mut world).unwrap().then.len(), most);
    }

    #[test]
    fn a_march_and_one_queued_after_it_heard_together_walk_in_turn() {
        let here = field();
        let mut world = World::new();
        regiment(&mut world, 0, 1, here);
        soldier(&mut world, 0, 1, here);
        let link = world.spawn(Commander { side: 0 }).id();
        let first = here + Vec2::new(array::marching().shortest * 0.75, 0.0);
        let second = first + Vec2::new(0.0, 400.0);
        let to = |to: Vec2, queued| March {
            squads: vec![1],
            to,
            queued,
            ..march()
        };
        let mut waiting = vec![(link, to(first, false)), (link, to(second, true))];
        for _ in 0..2 {
            waiting = world
                .run_system_once(
                    move |commanders: Query<&Commander>,
                          mut soldiers: Query<Ranks>,
                          mut regiments: Query<Commanded>,
                          mut banners: Query<(Entity, &mut Banner)>,
                          mut commands: Commands| {
                        let mut waiting = waiting.clone();
                        marches(
                            &mut waiting,
                            &commanders,
                            &mut soldiers,
                            &mut regiments,
                            &mut banners,
                            &mut commands,
                        );
                        waiting
                    },
                )
                .unwrap();
            world.flush();
        }
        assert!(waiting.is_empty());
        let on = banner(&mut world).expect("nothing marched");
        assert!(
            on.goal.distance(first) < 1.0,
            "it went at once to {}",
            on.goal
        );
        assert_eq!(on.then.len(), 1, "the queued march was lost");
    }

    #[test]
    fn a_queued_march_naming_an_enemy_squad_adds_nothing_to_their_banner() {
        let here = field();
        let mut world = World::new();
        soldier(&mut world, 1, 1, here);
        soldier(&mut world, 0, 1, here - Vec2::new(0.0, 300.0));
        let to = |to: Vec2, queued| March {
            squads: vec![1],
            to,
            queued,
            ..march()
        };
        let theirs = here + Vec2::new(400.0, 0.0);
        set_off(&mut world, to(theirs, false), Some(Commander { side: 1 }));
        world.flush();
        let ours = here - Vec2::new(400.0, 300.0);
        set_off(&mut world, to(ours, true), Some(Commander { side: 0 }));
        world.flush();
        let mut banners = world.query::<&Banner>();
        let raised: Vec<Banner> = banners.iter(&world).cloned().collect();
        let their = raised
            .iter()
            .find(|one| one.side == 1)
            .expect("their march went");
        assert!(their.then.is_empty(), "ours was queued on theirs");
        assert_eq!(their.goal, array::open_near(theirs));
        assert!(
            raised.iter().any(|one| one.side == 0),
            "ours did not go at once"
        );
    }

    #[test]
    fn a_queued_march_for_squads_on_no_march_goes_at_once() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        let ours = soldier(&mut world, 0, 1, here);
        let to = here + Vec2::new(60.0, 0.0);
        let order = March {
            squads: vec![1],
            to,
            queued: true,
            ..march()
        };
        ordered(&mut world, order, Some(side));
        assert_eq!(post(&world, ours), to);
    }

    #[test]
    fn a_queued_march_after_a_short_one_waits_until_the_short_stop_is_walked() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        regiment(&mut world, 0, 1, here);
        let ours = soldier(&mut world, 0, 1, here);
        let first = here + Vec2::new(array::marching().shortest * 0.75, 0.0);
        let second = first + Vec2::new(0.0, 400.0);
        let to = |to: Vec2, queued| March {
            squads: vec![1],
            to,
            queued,
            ..march()
        };
        set_off(&mut world, to(first, false), Some(side));
        set_off(&mut world, to(second, true), Some(side));
        world.flush();
        let on = banner(&mut world).expect("the short march held nothing to queue after");
        assert!(
            on.goal.distance(first) < 1.0,
            "it went at once to {}",
            on.goal
        );
        assert_eq!(on.then.len(), 1);
        assert_eq!(post(&world, ours), first);

        walk_banners(&mut world, 0.1);
        let on = banner(&mut world).expect("it gave up the short stop unwalked");
        assert!(on.goal.distance(first) < 1.0, "it left before it got there");

        world.get_mut::<Position>(ours).unwrap().0 = first;
        walk_banners(&mut world, 0.1);
        let on = banner(&mut world).expect("it stopped at the short stop");
        assert!(
            on.goal.distance(second) < array::drilled().file,
            "{}",
            on.goal
        );
    }

    #[test]
    fn a_column_puts_its_squads_one_behind_another_toward_the_goal() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        let front = soldier(&mut world, 0, 0, here + Vec2::new(0.0, 100.0));
        let back = soldier(&mut world, 0, 1, here - Vec2::new(0.0, 100.0));
        let to = here + Vec2::new(600.0, 0.0);
        let order = March {
            squads: vec![0, 1],
            to,
            shape: array::Shape::Column,
            ..march()
        };
        ordered(&mut world, order, Some(side));
        let (one, other) = (post(&world, front), post(&world, back));
        assert!(
            (one.y - other.y).abs() < array::drilled().file * 2.0,
            "{one} and {other} stand side by side"
        );
        assert!((one.x - other.x).abs() >= array::columning().along - 1.0);
    }

    #[test]
    fn a_wedge_leads_with_its_middle_squad_and_draws_its_flanks_back() {
        let side = Commander { side: 0 };
        let here = field();
        let mut world = World::new();
        let left = soldier(&mut world, 0, 0, here + Vec2::new(0.0, 100.0));
        let middle = soldier(&mut world, 0, 1, here);
        let right = soldier(&mut world, 0, 2, here - Vec2::new(0.0, 100.0));
        let to = here + Vec2::new(600.0, 0.0);
        let order = March {
            squads: vec![0, 1, 2],
            to,
            shape: array::Shape::Wedge,
            ..march()
        };
        ordered(&mut world, order, Some(side));
        let [left, middle, right] = [left, middle, right].map(|who| post(&world, who));
        let back = array::wedging().back;
        for flank in [left, right] {
            assert!(
                (middle.x - flank.x - back).abs() < 1.0,
                "{flank} is not drawn back from {middle}"
            );
        }
        assert!(left.y > middle.y && middle.y > right.y, "squads crossed");
    }

    /// The row is put on ground the world leaves open: every tile of it
    /// walkable, none safe ground, and the nearest town a good way off.
    #[test]
    fn the_field_is_open_ground_off_safe_ground() {
        const TOWN_EDGE: IVec2 = IVec2::splat(16);
        let ground = ground();
        let (low, high) = (ground.corner, ground.corner + ground.size);
        let tile = rareicon_world::TILE_SIZE as f32;
        for y in low.y..high.y {
            for x in low.x..high.x {
                let at = IVec2::new(x, y);
                assert!(
                    rareicon_world::height::walkable(at),
                    "{at} is not open ground"
                );
                assert!(
                    !mmorpg_net::dim2::in_sanctuary(at.as_vec2() * tile),
                    "{at} is safe"
                );
            }
        }
        for row in rareicon_world::settlement::settlements() {
            let (town_low, town_high) =
                (row.origin - TOWN_EDGE, row.origin + row.extent + TOWN_EDGE);
            let apart = high.cmple(town_low).any() || low.cmpge(town_high).any();
            assert!(apart, "the field runs into a settlement at {}", row.origin);
        }
        for side in 0..2 {
            let line = ground.line(side);
            assert_eq!(front_of(field(), side), line);
            assert!(rareicon_world::height::walkable(world_to_tile(line)));
        }
    }
}
