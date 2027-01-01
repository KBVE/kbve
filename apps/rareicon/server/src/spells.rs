//! Casting, ruled on here by the rows in `rareicon_world::spells` the offline
//! game reads. Every cast spends a rune -- see `pack` -- as well as its mana,
//! but a wand's, which spends only the mana and needs the wand in hand.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::Downed;
use mmorpg_net::dim2::{
    Afflicted, Beast, Blessed, CastRequest, Casting, Companion, Condition, Driven, Gnashed,
    Planted, Position, Spell, Surfaced, Thrown, Velocity, Wearing, open_to_players, sheltered,
    tick_of,
};
use mmorpg_net::{Health, Mana, PlayerId, TargetId};
use rareicon_world::heal::Heals;
use rareicon_world::items::Item;
use rareicon_world::spells::{SHIELD_HEALTH, WARDED_AGAINST, blessed, heal_mends, shield_armor};

use crate::minions::Raised;
use crate::session::Fallen;
use crate::sight::{Parish, Standing, cell_of};

pub struct SpellPlugin;

impl Plugin for SpellPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<crate::tools::Struck>()
            .add_observer(wear_wand)
            .add_systems(
                FixedUpdate,
                (
                    cool_down, hear_casts, heal, break_off, release, put_down, fly, wear_off,
                )
                    .chain()
                    // A shard's blow is taken off on the tick it lands.
                    .before(crate::combat::land),
            );
    }
}

/// A wand's spell begun is a use of the wand, whoever loosed it.
fn wear_wand(
    begun: On<Insert<Gathering>>,
    gathering: Query<&Gathering>,
    mut struck: MessageWriter<crate::tools::Struck>,
) {
    if gathering
        .get(begun.entity)
        .is_ok_and(|gathering| gathering.loosed())
    {
        struck.write(crate::tools::Struck {
            body: begun.entity,
            hand: rareicon_world::items::Slot::Sword,
        });
    }
}

/// Seconds until each spell can be cast again, by caster.
#[derive(Component, Debug, Default)]
pub struct Cooling(HashMap<Spell, f32>);

impl Cooling {
    pub fn ready(&self, spell: Spell) -> bool {
        self.0.get(&spell).is_none_or(|left| *left <= 0.0)
    }

    fn start(&mut self, spell: Spell) {
        self.0.insert(spell, spell.cooldown());
    }

    fn tick(&mut self, step: f32) {
        for left in self.0.values_mut() {
            *left -= step;
        }
    }
}

/// A cast paid for and gathering, and what it is aimed at.
#[derive(Component, Debug)]
pub struct Gathering {
    spell: Spell,
    toward: Vec2,
    on: Entity,
    left: f32,
}

impl Gathering {
    /// Whether it is a wand's, which leaves as it is asked rather than being
    /// stood still for.
    pub(crate) fn loosed(&self) -> bool {
        self.spell.wielded()
    }

    pub(crate) fn summons(&self) -> bool {
        self.spell.summons()
    }

    /// A wand's `spell`, loosed `toward` at `on` as it is asked for.
    pub(crate) fn wand(spell: Spell, toward: Vec2, on: Entity) -> Self {
        Gathering {
            spell,
            toward: toward.normalize_or(Vec2::X),
            on,
            left: spell.gathering(),
        }
    }
}

/// A body's casts, counted past the end of each: [`Casting`] comes off once
/// it has been drawn, and the next one must still be told from the last by a
/// screen that saw it.
#[derive(Component, Debug, Default)]
pub struct Casts {
    made: u8,
    shown: f32,
}

/// How long [`Casting`] outlives its gathering: long enough to reach every
/// screen even for an instant spell, and short, because a body come into view
/// in that time is drawn casting it.
const SHOWN_FOR: f32 = 0.5;

/// Counts a cast of `seconds` on `who` and says its number.
fn counted(commands: &mut Commands, who: Entity, casts: Option<Mut<Casts>>, seconds: f32) -> u8 {
    let shown = seconds + SHOWN_FOR;
    match casts {
        Some(mut casts) => {
            casts.made = casts.made.wrapping_add(1);
            casts.shown = shown;
            casts.made
        }
        None => {
            commands.entity(who).insert(Casts { made: 0, shown });
            0
        }
    }
}

/// What a Holy Shield lent, taken back by the same amounts when it ends.
#[derive(Component, Debug)]
pub struct Shielded {
    pub armor: u16,
    health: u16,
    left: f32,
}

/// Venom at or below this level is turned away.
#[derive(Component, Debug, Clone, Copy)]
pub struct Ward(pub u8);

/// A summoning has gone off and the ground may open: what a `SummonRequest` is
/// checked against. Seconds left to ask.
#[derive(Component, Debug)]
pub struct OwedSummon(pub f32);

/// How long after a summoning goes off its minion may be asked for. The
/// client's ritual plays on after the gathering, and asks at its end.
const SUMMON_OWED_FOR: f32 = 15.0;

/// A thrown spell in flight.
#[derive(Component, Debug)]
struct Bolt {
    spell: Spell,
    from: Entity,
    /// Whose party threw it, which it passes through.
    owner: Option<u64>,
    /// Whether the realm's watch threw it, which passes through anybody but a
    /// creature: a mage behind a ring of scouts looses through the ring.
    realms: bool,
    /// The war side that threw it, which it passes through.
    side: Option<u8>,
    /// Where it was let go, which a town's shelter is judged from.
    began: Vec2,
    toward: Vec2,
    left: f32,
}

/// What a cast needs of the body making it.
type Caster = (
    Entity,
    &'static ControlledBy,
    Option<&'static mut crate::pack::Carrying>,
    &'static Position,
    Option<&'static mut Mana>,
    Option<&'static mut Cooling>,
    Option<&'static Gathering>,
    Option<&'static mut Casts>,
    &'static Health,
    Option<&'static Wearing>,
    Option<&'static mut Gnashed>,
);

/// Who can cast: a body being steered, on its feet.
type Able = (With<Driven>, Without<Fallen>, Without<Downed>);

/// Every body a friendly spell can be laid on, by the name the wire uses.
type Friend = (
    Entity,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Position,
);

fn cool_down(time: Res<Time<Fixed>>, mut cooling: Query<&mut Cooling>) {
    let step = time.delta_secs();
    for mut cooling in cooling.iter_mut() {
        cooling.tick(step);
    }
}

#[allow(clippy::too_many_arguments)]
fn hear_casts(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    mut links: Query<(Entity, &mut MessageReceiver<CastRequest>)>,
    // A body on the ground has no hands free, and a heal on itself would get
    // it up; as offline, it casts nothing.
    mut casters: Query<Caster, Able>,
    friends: Query<Friend, Without<Fallen>>,
    raised: Raised,
    mut waiting: Local<Vec<(Entity, CastRequest)>>,
) {
    // Most ticks nobody casts, and the names are every friendly body's.
    let mut asked = std::mem::take(&mut *waiting);
    for (link, mut asks) in &mut links {
        asked.extend(asks.receive().map(|ask| (link, ask)));
    }
    if asked.is_empty() {
        return;
    }
    let named: HashMap<TargetId, (Entity, Vec2)> = friends
        .iter()
        .filter_map(|(who, id, companion, at)| {
            let name = match (id, companion) {
                (_, Some(companion)) => TargetId::Companion {
                    owner: companion.owner.0,
                    slot: companion.slot,
                },
                (Some(id), None) => TargetId::Player(id.0),
                (None, None) => return None,
            };
            Some((name, (who, at.0)))
        })
        .collect();

    let tick = tick_of(timeline.as_deref(), &time);
    *waiting = answer_all(&mut commands, asked, &mut casters, &named, &raised, tick);
}

/// Begins one cast a tick for a link, and so for the body it steers, and gives
/// back what is left to the next: a second would not see the [`Gathering`] the
/// first wrote through `commands`, and would write over it.
fn answer_all(
    commands: &mut Commands,
    asked: Vec<(Entity, CastRequest)>,
    casters: &mut Query<Caster, Able>,
    named: &HashMap<TargetId, (Entity, Vec2)>,
    raised: &Raised,
    tick: u32,
) -> Vec<(Entity, CastRequest)> {
    let mut begun = Vec::new();
    let mut left = Vec::new();
    for (link, ask) in asked {
        if begun.contains(&link) {
            left.push((link, ask));
        } else if answer(commands, link, ask, casters, named, raised, tick) {
            begun.push(link);
        }
    }
    left
}

/// Pays for and begins the cast `link` asked for, or refuses it. Whether it
/// began.
fn answer(
    commands: &mut Commands,
    link: Entity,
    ask: CastRequest,
    casters: &mut Query<Caster, Able>,
    named: &HashMap<TargetId, (Entity, Vec2)>,
    raised: &Raised,
    tick: u32,
) -> bool {
    let Some((who, _, bag, at, mana, cooling, gathering, casts, health, wearing, gnashed)) =
        casters
            .iter_mut()
            .find(|(_, owner, ..)| owner.owner == link)
    else {
        return false;
    };
    if health.is_dead() || gathering.is_some() {
        return false;
    }
    if ask.spell.summons() && raised.full(who) {
        debug!("refused {:?}: one still stands", ask.spell);
        // The caster's screen has spent the rune, and takes the bag it is sent
        // for a no: see `net::spells::hear_no` in the game.
        if let Some(mut bag) = bag {
            bag.set_changed();
        }
        return false;
    }
    if cooling
        .as_ref()
        .is_some_and(|cooling| !cooling.ready(ask.spell))
    {
        debug!("refused {:?}: too soon", ask.spell);
        return false;
    }
    let Some(on) = laid_on(ask, who, at.0, named) else {
        debug!("refused {:?}: nobody to lay it on", ask.spell);
        return false;
    };
    let cost = ask.spell.draws().min(u32::from(u16::MAX)) as u16;
    let Some(mut mana) = mana else {
        return false;
    };
    if mana.current < cost {
        debug!("refused {:?}: out of mana", ask.spell);
        return false;
    }
    if ask.spell.wielded() {
        if crate::pack::hands(wearing).wand != Some(ask.spell) {
            debug!("refused {:?}: no wand in hand", ask.spell);
            return false;
        }
    } else {
        // A rune out of the caster's own bag, as offline.
        let rune = Item::rune(ask.spell);
        if !bag.is_some_and(|mut bag| bag.spend_one(|held| held.item == rune)) {
            debug!("refused {:?}: no rune", ask.spell);
            return false;
        }
    }
    mana.spend(cost);
    match cooling {
        Some(mut cooling) => cooling.start(ask.spell),
        None => {
            let mut fresh = Cooling::default();
            fresh.start(ask.spell);
            commands.entity(who).insert(fresh);
        }
    }
    let seconds = ask.spell.gathering();
    commands.entity(who).insert(Gathering {
        spell: ask.spell,
        toward: ask.toward.normalize_or(Vec2::X),
        on,
        left: seconds,
    });
    // A wand is swung, not read: counted as a blow, which every other screen
    // plays as a slash, and never as a cast.
    if ask.spell.wielded() {
        crate::combat::swing(commands, who, gnashed, ask.toward, Planted::swing(tick));
        return true;
    }
    // Drawn on every other screen for as long as it gathers.
    let cast = counted(commands, who, casts, seconds);
    commands.entity(who).insert(Casting {
        spell: ask.spell,
        seconds,
        toward: ask.toward,
        cast,
    });
    true
}

/// A body nobody steers that heals itself once it is down to half, paid in
/// mana alone: a rune is what a player's bag spends, and a body the simulation
/// keeps has no bag to restock.
#[derive(Component, Debug, Default)]
pub struct HealsSelf;

/// What a body that heals itself needs to.
type Healing = (
    Entity,
    &'static Health,
    &'static mut Mana,
    &'static mut Velocity,
    Option<&'static mut Cooling>,
    Option<&'static mut Casts>,
);

/// A body that heals, itself or its band on its mana, and is not already
/// gathering, nor down.
type FreeToHeal = (
    Or<(With<HealsSelf>, With<Heals>)>,
    Without<Gathering>,
    Without<Fallen>,
    Without<Downed>,
);

/// Who a healer is to whom it would heal: where it stands, whether it heals
/// itself, how it heals others, and its band.
type Healer = (
    &'static Position,
    Has<HealsSelf>,
    Option<&'static Heals>,
    Option<&'static crate::band::InBand>,
);

/// Whether a body is hurt enough to be healed: down to half.
fn wants_healing(health: &Health) -> bool {
    !health.is_dead() && health.current.saturating_mul(2) < health.max
}

/// Stops, drops any fight, and gathers a heal on whoever of itself and, for
/// a body that heals by mana, its band in reach is the most hurt, by the same
/// gathering a player's cast goes through: moving breaks it off, and
/// `release` lands it. A paladin's heal and a scout's on itself are the one
/// cast.
fn heal(
    mut commands: Commands,
    mut bodies: Query<(Healing, Healer), FreeToHeal>,
    bands: Query<&crate::band::Band>,
    mates: Query<(&Position, &Health)>,
) {
    let spell = Spell::Heal;
    let cost = spell.draws().min(u32::from(u16::MAX)) as u16;
    for ((who, health, mut mana, mut velocity, cooling, casts), (at, itself, heals, band)) in
        bodies.iter_mut()
    {
        let others = heals.is_some_and(|heals| heals.contains(Heals::BY_MANA));
        let share = |health: &Health| f32::from(health.current) / f32::from(health.max.max(1));
        let own = (itself && wants_healing(health)).then_some((who, at.0, share(health)));
        let mate = band
            .filter(|_| others)
            .and_then(|band| bands.get(band.0).ok())
            .into_iter()
            .flat_map(|band| band.iter())
            .filter(|mate| *mate != who)
            .filter_map(|mate| {
                let (there, health) = mates.get(mate).ok()?;
                (wants_healing(health) && there.0.distance(at.0) <= spell.reach()).then_some((
                    mate,
                    there.0,
                    share(health),
                ))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((on, there, _)) = own
            .into_iter()
            .chain(mate)
            .min_by(|a, b| a.2.total_cmp(&b.2))
        else {
            continue;
        };
        let toward = (there - at.0).try_normalize().unwrap_or(Vec2::X);
        if mana.current < cost
            || cooling
                .as_ref()
                .is_some_and(|cooling| !cooling.ready(spell))
        {
            continue;
        }
        mana.spend(cost);
        match cooling {
            Some(mut cooling) => cooling.start(spell),
            None => {
                let mut fresh = Cooling::default();
                fresh.start(spell);
                commands.entity(who).insert(fresh);
            }
        }
        velocity.set_if_neq(Velocity(Vec2::ZERO));
        let seconds = spell.gathering();
        let cast = counted(&mut commands, who, casts, seconds);
        commands.entity(who).insert((
            Gathering {
                spell,
                toward,
                on,
                left: seconds,
            },
            Casting {
                spell,
                seconds,
                toward,
                cast,
            },
        ));
    }
}

/// Who a cast lands on: the caster, or a friend in reach for a spell that
/// lands on friends. `None` refuses it.
fn laid_on(
    ask: CastRequest,
    caster: Entity,
    from: Vec2,
    named: &HashMap<TargetId, (Entity, Vec2)>,
) -> Option<Entity> {
    let Some(target) = ask.on else {
        return Some(caster);
    };
    let (them, there) = *named.get(&target)?;
    if them == caster {
        return Some(caster);
    }
    (ask.spell.lands_on_a_friend() && from.distance(there) <= ask.spell.reach()).then_some(them)
}

/// A caster who moves breaks the gathering off and loses what it cost, as
/// offline. A wand's goes as it is asked for, on the move or not.
fn break_off(
    mut commands: Commands,
    moving: Query<(Entity, &Gathering, &Velocity, &Health, Has<Downed>)>,
) {
    for (who, gathering, velocity, health, downed) in moving.iter() {
        let stood_for = !gathering.spell.wielded() && velocity.0 != Vec2::ZERO;
        if stood_for || health.is_dead() || downed {
            commands.entity(who).remove::<(Gathering, Casting)>();
        }
    }
}

/// Left on, a cast long over is drawn again on every screen the body comes
/// into view on.
fn put_down(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut shown: Query<(Entity, &mut Casts), With<Casting>>,
) {
    let step = time.delta_secs();
    for (who, mut casts) in shown.iter_mut() {
        casts.shown -= step;
        if casts.shown <= 0.0 {
            commands.entity(who).remove::<Casting>();
        }
    }
}

/// What casting does, once the gathering is done.
type Laid = (
    &'static mut Health,
    Option<&'static mut Shielded>,
    Option<&'static mut Afflicted>,
);

/// A body whose gathering is running down, and whose it is.
type Releasing = (
    Entity,
    &'static mut Gathering,
    &'static Position,
    Option<&'static ControlledBy>,
    Option<&'static PlayerId>,
    Option<&'static crate::conduct::Conduct>,
    Option<&'static Burst>,
    Option<&'static mmorpg_net::dim2::Soldier>,
);

/// A thrown spell loosed as a ring rather than once: `count` of it, evenly
/// round the caster from the way it faced, none going further than `reach`.
/// A mage's frost nova is its wand's shard so: each breaks on the first foe
/// in its line, and a client shows every one that stops short as a burst of
/// frost where it stopped.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Burst {
    pub count: u8,
    pub reach: f32,
}

#[allow(clippy::too_many_arguments)]
fn release(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    parish: Option<ResMut<Parish>>,
    allocator: Option<ResMut<RoomAllocator>>,
    peers: Query<&RemoteId>,
    mut casters: Query<Releasing>,
    mut bodies: Query<Laid>,
) {
    let step = time.delta_secs();
    let mut rooms = parish.zip(allocator);
    for (who, mut gathering, at, control, id, conduct, burst, soldier) in casters.iter_mut() {
        gathering.left -= step;
        if gathering.left > 0.0 {
            continue;
        }
        commands.entity(who).remove::<(Gathering, Burst)>();
        match gathering.spell {
            Spell::Heal => {
                if let Ok((mut health, ..)) = bodies.get_mut(gathering.on)
                    && !health.is_dead()
                {
                    health.restore(heal_mends());
                    // Mended by another pair of hands gets a body up, as
                    // `vitals::mended` does offline.
                    if gathering.on != who {
                        commands.entity(gathering.on).remove::<Downed>();
                    }
                }
            }
            Spell::HolyShield => {
                let Ok((mut health, shielded, afflicted)) = bodies.get_mut(gathering.on) else {
                    continue;
                };
                if health.is_dead() {
                    continue;
                }
                bless(
                    &mut commands,
                    gathering.on,
                    &mut health,
                    shielded,
                    afflicted,
                );
            }
            Spell::VenomBolt | Spell::IceShard => {
                let (count, reach) = burst.map_or((1, gathering.spell.reach()), |burst| {
                    (burst.count.max(1), burst.reach.min(gathering.spell.reach()))
                });
                // To everybody but the caster, whose own screen threw it
                // already; into the room it flies through, as `minions` does.
                // A body nobody steers threw it on nobody's screen, so to all.
                let caster = control.and_then(|control| peers.get(control.owner).ok());
                let others = match (control, caster) {
                    (None, _) => Some(NetworkTarget::All),
                    (Some(_), Some(caster)) => Some(NetworkTarget::AllExceptSingle(caster.0)),
                    (Some(_), None) => None,
                };
                let realms = id.is_none()
                    && conduct.is_some_and(|conduct| conduct.side == crate::conduct::Side::Realm);
                for k in 0..count {
                    let turn = std::f32::consts::TAU * f32::from(k) / f32::from(count);
                    let toward = Vec2::from_angle(turn).rotate(gathering.toward);
                    let bolt = commands
                        .spawn((
                            Bolt {
                                spell: gathering.spell,
                                from: who,
                                owner: id.map(|id| id.0),
                                realms,
                                side: soldier.map(|soldier| soldier.side),
                                began: at.0,
                                toward,
                                left: reach,
                            },
                            Position(at.0),
                            Thrown {
                                spell: gathering.spell,
                                toward,
                            },
                        ))
                        .id();
                    if let (Some((parish, allocator)), Some(others)) =
                        (rooms.as_mut(), others.clone())
                    {
                        let cell = cell_of(at.0);
                        let room = parish.room(cell, allocator);
                        commands.entity(bolt).insert((
                            Replicate::to_clients(others.clone()),
                            InterpolationTarget::to_clients(others),
                            Standing(cell),
                            Rooms::single(room),
                        ));
                    }
                }
            }
            Spell::SummonMinion => {
                commands.entity(who).insert(OwedSummon(SUMMON_OWED_FOR));
            }
        }
    }
}

/// A second blessing restarts the shield without lending a second set of
/// numbers, as offline.
pub(crate) fn bless(
    commands: &mut Commands,
    on: Entity,
    health: &mut Health,
    shielded: Option<Mut<Shielded>>,
    afflicted: Option<Mut<Afflicted>>,
) {
    let (current, max) = blessed(
        u32::from(health.current),
        u32::from(health.max),
        shielded.is_none(),
    );
    health.max = max.min(u32::from(u16::MAX)) as u16;
    health.current = current.min(u32::from(health.max)) as u16;
    match shielded {
        Some(mut already) => {
            already.left = Spell::HolyShield.seconds();
        }
        None => {
            let lent = SHIELD_HEALTH as u16;
            commands.entity(on).insert((
                Shielded {
                    armor: shield_armor() as u16,
                    health: lent,
                    left: Spell::HolyShield.seconds(),
                },
                Ward(WARDED_AGAINST),
                Blessed,
            ));
        }
    }
    if let Some(mut afflicted) = afflicted
        && afflicted
            .course(Condition::Venom)
            .is_some_and(|venom| venom.level <= WARDED_AGAINST)
    {
        afflicted.cure(Condition::Venom);
        if afflicted.is_empty() {
            commands.entity(on).remove::<Afflicted>();
        }
    }
}

/// A shield ends when its time is up or its body dies, and gives back exactly
/// what it lent.
fn wear_off(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut shielded: Query<(Entity, &mut Shielded, &mut Health)>,
    mut owed: Query<(Entity, &mut OwedSummon)>,
) {
    let step = time.delta_secs();
    for (who, mut shield, mut health) in shielded.iter_mut() {
        shield.left -= step;
        if shield.left > 0.0 && !health.is_dead() {
            continue;
        }
        health.max = health.max.saturating_sub(shield.health);
        health.current = health.current.min(health.max);
        commands.entity(who).remove::<(Shielded, Ward, Blessed)>();
    }
    for (who, mut owes) in owed.iter_mut() {
        owes.0 -= step;
        if owes.0 <= 0.0 {
            commands.entity(who).remove::<OwedSummon>();
        }
    }
}

/// What a bolt can hit: anything alive with health, and a burrower only while
/// it is up.
type Target = (
    Entity,
    &'static Position,
    &'static Health,
    Option<&'static Beast>,
    Has<Surfaced>,
    Option<&'static Ward>,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    Option<&'static mmorpg_net::dim2::Soldier>,
);

/// What a bolt can find: a body with health, not asleep where nobody is.
type Awake = (With<Health>, Without<crate::dormant::Dormant>);

/// World units a side of a cell bodies are filed in for bolts to find.
const BOLT_CELL: f32 = 64.0;

/// Bodies by the cell they stand in, kept from tick to tick.
type BoltGrid = bevy::platform::collections::HashMap<IVec2, Vec<Entity>>;

fn bolt_cell(at: Vec2) -> IVec2 {
    (at / BOLT_CELL).floor().as_ivec2()
}

/// Flies each bolt along its line and lands it on the first body it touches,
/// by the ground under it, as offline: venom for a bolt, a blow for a spell
/// that [hurts](Spell::hurts). Every one breaks on rock and walls, passes
/// through its thrower's own party, and lands on nobody a swing from where it
/// was let go could not, as `combat::throw` rules: venom let off that leash
/// poisoned a party-mate in town through a wall.
#[allow(clippy::too_many_arguments)]
fn fly(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    hours: Option<Res<crate::hours::Hours>>,
    mut bolts: Query<(Entity, &mut Bolt, &mut Position), Without<Health>>,
    bodies: Query<Target>,
    (awake, mut grid): (Query<(Entity, &Position), Awake>, Local<BoltGrid>),
    mut landed: MessageWriter<crate::combat::Landed>,
    mut fights: crate::payout::Fights,
) {
    if bolts.is_empty() {
        return;
    }
    // Filed once a tick a bolt is in the air, so each bolt weighs the bodies
    // round it: weighing every body in the realm for every bolt, every tick,
    // was most of what a volley cost.
    grid.retain(|_, cell| {
        let stood_in = !cell.is_empty();
        cell.clear();
        stood_in
    });
    for (who, at) in &awake {
        grid.entry(bolt_cell(at.0)).or_default().push(who);
    }
    for (bolt_entity, mut bolt, mut at) in bolts.iter_mut() {
        let travelled = (time.delta_secs() * bolt.spell.speed()).min(bolt.left);
        let was = at.0;
        at.0 += bolt.toward * travelled;
        bolt.left -= travelled;
        let hurts = bolt.spell.hurts();

        let girth = bolt.spell.girth();
        let (low, high) = (
            bolt_cell(at.0 - Vec2::splat(girth)),
            bolt_cell(at.0 + Vec2::splat(girth)),
        );
        let near = (low.y..=high.y)
            .flat_map(|y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
            .filter_map(|cell| grid.get(&cell))
            .flatten()
            .filter_map(|who| bodies.get(*who).ok());
        let hit = near
            .filter(|(who, _, health, beast, up, .., soldier)| {
                let enemy = bolt
                    .side
                    .zip(*soldier)
                    .is_some_and(|(side, soldier)| side != soldier.side);
                *who != bolt.from
                    && !health.is_dead()
                    && (!bolt.realms
                        || enemy
                        || beast.is_some_and(|beast| beast.npc.is_realms_enemy()))
                    && beast.is_none_or(|beast| mmorpg_net::dim2::open_to_blows(beast.npc, *up))
            })
            .filter(|(_, there, _, beast, _, _, id, companion, _)| {
                let ours = bolt.owner.is_some_and(|owner| {
                    id.is_some_and(|id| id.0 == owner)
                        || companion.is_some_and(|companion| companion.owner.0 == owner)
                });
                let shut =
                    bolt.owner.is_some() && open_to_players(*id, *companion, *beast).is_none();
                !(ours || shut || sheltered(bolt.began, there.0, beast.is_some()))
            })
            .map(|(who, there, _, _, _, ward, ..)| (who, there.0.distance(at.0), ward.copied()))
            .filter(|(_, away, ..)| *away <= girth)
            .min_by(|a, b| a.1.total_cmp(&b.1));

        if let Some((who, _, ward)) = hit {
            if hurts {
                let hurt = bolt.spell.hurt().min(u32::from(u16::MAX)) as u16;
                landed.write(crate::combat::Landed {
                    from: bolt.from,
                    on: who,
                    hurt,
                    venom: None,
                    bleed: None,
                });
                if bolt.spell == Spell::IceShard {
                    let skill = rareicon_world::items::WANDCRAFT;
                    crate::payout::fought(&mut fights, bolt.from, skill, hurt);
                }
            } else {
                let level = bolt.spell.power().max(0) as u8;
                let now = crate::combat::now_of(hours.as_deref());
                dose(&mut commands, bolt.from, who, level, ward, now);
            }
            commands.entity(bolt_entity).despawn();
            continue;
        }
        let broke = rareicon_world::spells::breaks(bolt.began, was, at.0);
        if bolt.left <= 0.0 || broke {
            commands.entity(bolt_entity).despawn();
        }
    }
}

/// Venom of `level` from `from` on `who`, unless a ward turns it away: the rule
/// a bite and a bolt both answer to.
pub fn dose(
    commands: &mut Commands,
    from: Entity,
    who: Entity,
    level: u8,
    ward: Option<Ward>,
    now: rareicon_world::WorldTime,
) {
    if level == 0 || ward.is_some_and(|ward| level <= ward.0) {
        return;
    }
    crate::combat::afflict_with(commands, from, who, Condition::Venom, level, now);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_healer(current: u16) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, heal);
        let body = app
            .world_mut()
            .spawn((
                Health { current, max: 350 },
                Mana::full(450),
                Velocity(Vec2::new(30.0, 0.0)),
                Position(Vec2::ZERO),
                HealsSelf,
            ))
            .id();
        (app, body)
    }

    #[test]
    fn a_body_past_half_heals_itself_on_its_mana() {
        let (mut app, body) = a_healer(100);
        app.update();
        let world = app.world();
        assert!(world.get::<Gathering>(body).is_some(), "it did not cast");
        assert_eq!(
            u32::from(world.get::<Mana>(body).unwrap().current),
            450 - Spell::Heal.draws()
        );
        assert_eq!(
            world.get::<Velocity>(body).unwrap().0,
            Vec2::ZERO,
            "it cast on the move"
        );
    }

    /// One who heals by mana heals the most hurt of its band in reach, by
    /// the same cast it heals itself by; one who heals by hand does not.
    #[test]
    fn a_paladin_heals_its_hurt_band_mate_on_its_mana() {
        for (heals, casts) in [(Heals::BY_MANA, true), (Heals::BY_HAND, false)] {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins).add_systems(Update, heal);
            let band = app.world_mut().spawn_empty().id();
            let hurt = app
                .world_mut()
                .spawn((
                    Health {
                        current: 50,
                        max: 350,
                    },
                    Position(Vec2::new(Spell::Heal.reach() / 2.0, 0.0)),
                    crate::band::InBand(band),
                ))
                .id();
            let paladin = app
                .world_mut()
                .spawn((
                    Health::full(350),
                    Mana::full(450),
                    Velocity(Vec2::ZERO),
                    Position(Vec2::ZERO),
                    crate::band::InBand(band),
                    heals,
                ))
                .id();
            app.update();
            let on = app
                .world()
                .get::<Gathering>(paladin)
                .map(|gathering| gathering.on);
            assert_eq!(on, casts.then_some(hurt), "healing by {heals:?}");
        }
    }

    #[test]
    fn a_body_still_over_half_saves_its_mana() {
        let (mut app, body) = a_healer(300);
        app.update();
        assert!(app.world().get::<Gathering>(body).is_none());
        assert_eq!(app.world().get::<Mana>(body).unwrap().current, 450);
    }

    fn arena() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<crate::combat::Landed>()
            .init_resource::<crate::stow::Beds>()
            .add_plugins(crate::tools::ToolPlugin)
            .add_observer(wear_wand)
            .add_systems(
                Update,
                (break_off, release, fly, wear_off, crate::combat::land).chain(),
            );
        app
    }

    /// A start a shard's whole flight east of is open ground and out of any
    /// town, so what stops it is what the test put there.
    fn open_line() -> Vec2 {
        let reach = Spell::IceShard.reach() * 2.0;
        (0..64)
            .map(|step| Vec2::new(8.0 + step as f32 * 97.0, 8.0 - step as f32 * 61.0))
            .find(|start| {
                let end = *start + Vec2::X * reach;
                !rareicon_world::spells::breaks(*start, *start, end)
                    && !sheltered(*start, end, false)
            })
            .expect("somewhere near the origin is open ground")
    }

    /// A player standing at `at` with `mana` tenths, in `kit`, steered by `link`.
    fn wielder(
        world: &mut World,
        at: Vec2,
        mana: u16,
        kit: Vec<rareicon_world::items::Garb>,
    ) -> (Entity, Entity) {
        let link = world.spawn_empty().id();
        let who = world
            .spawn((
                ControlledBy {
                    owner: link,
                    lifetime: default(),
                },
                Driven,
                PlayerId(7),
                Position(at),
                Velocity(Vec2::ZERO),
                Health::full(1000),
                Mana {
                    current: mana,
                    ..Mana::full(1000)
                },
                Wearing(rareicon_world::items::Wardrobe::of(kit)),
            ))
            .id();
        (link, who)
    }

    fn wand() -> Vec<rareicon_world::items::Garb> {
        use rareicon_world::items::{Garb, Slot, WAND, WOODEN};
        vec![Garb::new(Slot::Sword, WAND, WOODEN)]
    }

    fn shard_asked(world: &mut World, link: Entity) {
        cast_asked(world, link, Spell::IceShard);
    }

    fn cast_asked(world: &mut World, link: Entity, spell: Spell) {
        casts_asked(world, link, &[spell]);
    }

    /// All in one tick; gives back what is left to the next.
    fn casts_asked(
        world: &mut World,
        link: Entity,
        spells: &[Spell],
    ) -> Vec<(Entity, CastRequest)> {
        let ask = |&spell| CastRequest {
            spell,
            toward: Vec2::X,
            on: None,
        };
        let asked = spells.iter().map(|spell| (link, ask(spell))).collect();
        answered(world, asked)
    }

    fn answered(
        world: &mut World,
        asked: Vec<(Entity, CastRequest)>,
    ) -> Vec<(Entity, CastRequest)> {
        use bevy::ecs::system::RunSystemOnce;
        world
            .run_system_once(
                move |mut commands: Commands, mut casters: Query<Caster, Able>, raised: Raised| {
                    answer_all(
                        &mut commands,
                        asked.clone(),
                        &mut casters,
                        &HashMap::default(),
                        &raised,
                        0,
                    )
                },
            )
            .expect("the cast was heard")
    }

    /// A refused one is told by its bag, sent again though nothing left it.
    #[test]
    fn a_summon_past_the_limit_costs_nothing() {
        use mmorpg_net::dim2::Minion;
        use rareicon_world::items::{Pack, Stack};

        let minion = |owner, risen| Minion {
            ground: rareicon_world::terrain::Footing::Grass,
            owner: PlayerId(owner),
            risen,
        };
        let spell = Spell::SummonMinion;
        for (has, may, standing, owed) in [
            ("none", true, None, false),
            ("somebody else's", true, Some(minion(8, false)), false),
            ("one standing", false, Some(minion(7, false)), false),
            ("one risen", false, Some(minion(7, true)), false),
            ("one its companion is owed", false, None, true),
        ] {
            let mut world = World::new();
            let (link, who) = wielder(&mut world, Vec2::ZERO, 1000, Vec::new());
            let mut bag = Pack::of(4);
            bag.take_in(Stack::new(Item::rune(spell), 2));
            world.entity_mut(who).insert(crate::pack::Carrying(bag));
            if let Some(minion) = standing {
                world.spawn(minion);
            }
            if owed {
                let companion = Companion {
                    owner: PlayerId(7),
                    slot: 1,
                };
                world.spawn((companion, OwedSummon(SUMMON_OWED_FOR)));
            }
            let told = |world: &World| {
                let bag = world.entity(who).get_ref::<crate::pack::Carrying>();
                bag.expect("it has a bag").last_changed()
            };
            let before = told(&world);
            world.increment_change_tick();
            cast_asked(&mut world, link, spell);

            assert_ne!(told(&world), before, "{has}: the bag is not told again");
            let body = world.entity(who);
            let bag = body.get::<crate::pack::Carrying>().unwrap();
            let runes = bag.count(|held| held.item == Item::rune(spell));
            let mana = u32::from(body.get::<Mana>().unwrap().current);
            let spent = if may { (1, spell.draws()) } else { (0, 0) };
            assert_eq!((2 - runes, 1000 - mana), spent, "{has}: rune and mana");
            assert_eq!(body.contains::<Cooling>(), may, "{has}: the cooldown");
            assert_eq!(body.contains::<Gathering>(), may, "{has}: the cast");
        }
    }

    fn give_runes(world: &mut World, who: Entity, spell: Spell, count: u16) {
        use rareicon_world::items::{Pack, Stack};
        let mut bag = Pack::of(4);
        bag.take_in(Stack::new(Item::rune(spell), count));
        world.entity_mut(who).insert(crate::pack::Carrying(bag));
    }

    /// Runes of `spell` in the bag, and mana.
    fn purse(world: &World, who: Entity, spell: Spell) -> (u32, u32) {
        let bag = world.get::<crate::pack::Carrying>(who).unwrap();
        let runes = bag.count(|held| held.item == Item::rune(spell));
        let mana = world.get::<Mana>(who).unwrap().current;
        (runes.into(), mana.into())
    }

    #[test]
    fn two_summons_in_one_tick_are_one_cast() {
        let spell = Spell::SummonMinion;
        assert!(2 * spell.draws() <= 1000, "no mana for a second");
        let mut world = World::new();
        let (link, who) = wielder(&mut world, Vec2::ZERO, 1000, Vec::new());
        give_runes(&mut world, who, spell, 2);

        let left = casts_asked(&mut world, link, &[spell, spell]);
        assert!(world.get::<Gathering>(who).is_some());
        assert_eq!(purse(&world, who, spell), (1, 1000 - spell.draws()));

        assert!(answered(&mut world, left).is_empty());
        assert_eq!(purse(&world, who, spell), (1, 1000 - spell.draws()));
    }

    #[test]
    fn a_shot_and_a_summon_in_one_tick_are_both_cast() {
        let (shot, summon) = (Spell::IceShard, Spell::SummonMinion);
        let mut app = arena();
        let (link, who) = wielder(app.world_mut(), open_line(), 1000, wand());
        give_runes(app.world_mut(), who, summon, 2);

        let left = casts_asked(app.world_mut(), link, &[shot, summon]);
        tick(&mut app, 1.0 / 30.0);
        assert_eq!(shards(app.world_mut()), 1, "no shard left the wand");

        assert!(answered(app.world_mut(), left).is_empty());
        let gathering = app.world().get::<Gathering>(who);
        assert!(gathering.is_some_and(Gathering::summons), "no summon");
        let spent = shot.draws() + summon.draws();
        assert_eq!(purse(app.world(), who, summon), (1, 1000 - spent));
    }

    fn shards(world: &mut World) -> usize {
        world
            .query::<&Bolt>()
            .iter(world)
            .filter(|bolt| bolt.spell == Spell::IceShard)
            .count()
    }

    #[test]
    fn a_wand_in_hand_looses_a_shard_for_five_mana() {
        let mut app = arena();
        let (link, who) = wielder(app.world_mut(), open_line(), 1000, wand());
        shard_asked(app.world_mut(), link);
        tick(&mut app, 1.0 / 30.0);
        assert_eq!(
            u32::from(app.world().get::<Mana>(who).unwrap().current),
            1000 - 5 * rareicon_world::sheet::SCALE
        );
        assert_eq!(shards(app.world_mut()), 1, "no shard left the wand");
        assert_eq!(
            app.world().get::<Gnashed>(who).map(|blows| blows.count),
            Some(1),
            "the wand was not swung on everybody else's screen"
        );
        assert!(
            app.world().get::<Casting>(who).is_none(),
            "a wand was read like a rune"
        );
    }

    /// Each cast wears the wand it is loosed from, and the last it has in it
    /// breaks it out of the hand, which then looses nothing.
    #[test]
    fn a_wand_wears_by_its_casts_and_breaks() {
        let mut app = arena();
        let nearly = crate::tools::tests::nearly_through(wand()[0], 2);
        let (link, who) = wielder(app.world_mut(), open_line(), 1000, vec![nearly]);
        let cast = |app: &mut App| {
            app.world_mut().entity_mut(who).remove::<Cooling>();
            shard_asked(app.world_mut(), link);
            tick(app, 1.0 / 30.0);
        };
        let held = |app: &App| {
            app.world()
                .get::<Wearing>(who)
                .unwrap()
                .0
                .get(rareicon_world::items::Slot::Sword)
        };
        cast(&mut app);
        assert_eq!(held(&app).map(crate::tools::tests::uses_left), Some(1));
        cast(&mut app);
        assert_eq!(held(&app), None, "a spent wand still in hand");
        let mana = app.world().get::<Mana>(who).unwrap().current;
        cast(&mut app);
        assert_eq!(
            app.world().get::<Mana>(who).unwrap().current,
            mana,
            "a broken wand cast"
        );
    }

    #[test]
    fn a_wand_short_of_five_mana_looses_nothing() {
        let mut app = arena();
        let short = (5 * rareicon_world::sheet::SCALE - 1) as u16;
        let (link, who) = wielder(app.world_mut(), open_line(), short, wand());
        shard_asked(app.world_mut(), link);
        tick(&mut app, 1.0 / 30.0);
        assert_eq!(app.world().get::<Mana>(who).unwrap().current, short);
        assert_eq!(shards(app.world_mut()), 0);
    }

    #[test]
    fn a_sword_in_hand_looses_no_shard() {
        let mut app = arena();
        let kit = rareicon_world::items::kit_worn(0);
        let (link, who) = wielder(app.world_mut(), open_line(), 1000, kit);
        shard_asked(app.world_mut(), link);
        tick(&mut app, 1.0 / 30.0);
        assert_eq!(app.world().get::<Mana>(who).unwrap().current, 1000);
        assert_eq!(shards(app.world_mut()), 0);
    }

    /// A shard loosed from `from`, east, and a body `ahead` of it.
    fn shot_at(ahead: &[f32]) -> (App, Vec<Entity>) {
        let mut app = arena();
        let from = open_line();
        let (_, who) = wielder(app.world_mut(), from, 1000, wand());
        app.world_mut().entity_mut(who).insert(Gathering {
            spell: Spell::IceShard,
            toward: Vec2::X,
            on: who,
            left: 0.0,
        });
        let bodies = ahead
            .iter()
            .enumerate()
            .map(|(nth, away)| {
                app.world_mut()
                    .spawn((
                        PlayerId(100 + nth as u64),
                        Position(from + Vec2::X * *away),
                        Health::full(1000),
                    ))
                    .id()
            })
            .collect();
        for _ in 0..60 {
            tick(&mut app, 1.0 / 30.0);
        }
        (app, bodies)
    }

    fn hurt(app: &App, who: Entity) -> bool {
        app.world().get::<Health>(who).unwrap().current < 1000
    }

    #[test]
    fn a_shard_hurts_the_first_body_in_its_way_and_only_that() {
        let (app, bodies) = shot_at(&[40.0, 60.0]);
        assert_eq!(
            u32::from(app.world().get::<Health>(bodies[0]).unwrap().current),
            // Through a body's guard, as a blow is.
            1000 - rareicon_world::sheet::through(
                Spell::IceShard.hurt(),
                rareicon_world::sheet::PLAYER.guard()
            ),
            "the shard did not land on the first body for its row's power"
        );
        assert!(!hurt(&app, bodies[1]), "the shard went through");
    }

    #[test]
    fn a_shard_past_its_range_hurts_nobody() {
        let beyond = Spell::IceShard.reach() + Spell::IceShard.girth() + 8.0;
        let (mut app, bodies) = shot_at(&[beyond]);
        assert!(!hurt(&app, bodies[0]), "the shard flew past its range");
        assert_eq!(shards(app.world_mut()), 0, "a spent shard is still flying");
    }

    #[test]
    fn a_shard_passes_through_its_own_party() {
        let mut app = arena();
        let from = open_line();
        let (_, who) = wielder(app.world_mut(), from, 1000, wand());
        app.world_mut().entity_mut(who).insert(Gathering {
            spell: Spell::IceShard,
            toward: Vec2::X,
            on: who,
            left: 0.0,
        });
        let ours = app
            .world_mut()
            .spawn((
                Companion {
                    owner: PlayerId(7),
                    slot: 1,
                },
                Position(from + Vec2::X * 30.0),
                Health::full(1000),
            ))
            .id();
        let theirs = app
            .world_mut()
            .spawn((
                PlayerId(9),
                Position(from + Vec2::X * 60.0),
                Health::full(1000),
            ))
            .id();
        for _ in 0..60 {
            tick(&mut app, 1.0 / 30.0);
        }
        assert!(!hurt(&app, ours), "a shard broke on its thrower's friend");
        assert!(hurt(&app, theirs), "a friend in the way stopped the shard");
    }

    /// A mage of the watch looses through the scouts ringing its quarry and
    /// lands on the creature behind them.
    #[test]
    fn a_watch_shard_passes_through_the_realm_to_its_foe() {
        let mut app = arena();
        let from = open_line();
        let mage = app
            .world_mut()
            .spawn((
                Position(from),
                Velocity(Vec2::ZERO),
                Health::full(1000),
                crate::conduct::Conduct::fighter(crate::conduct::Style::Cast, 128.0, from, 240.0),
            ))
            .id();
        let scout = app
            .world_mut()
            .spawn((Position(from + Vec2::X * 30.0), Health::full(1000)))
            .id();
        let goblin = app
            .world_mut()
            .spawn((
                Beast {
                    npc: rareicon_world::sheet::NpcId::of("goblin"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(from + Vec2::X * 60.0),
                Health::full(1000),
            ))
            .id();
        app.world_mut()
            .entity_mut(mage)
            .insert(Gathering::wand(Spell::IceShard, Vec2::X, goblin));
        for _ in 0..60 {
            tick(&mut app, 1.0 / 30.0);
        }
        assert!(!hurt(&app, scout), "a shard broke on the watch");
        assert!(hurt(&app, goblin), "the scout in the way stopped the shard");
    }

    #[test]
    fn a_soldier_s_shard_passes_its_own_side_and_lands_on_the_other() {
        use mmorpg_net::dim2::Soldier;
        let mut app = arena();
        let from = open_line();
        let mage = app
            .world_mut()
            .spawn((
                Soldier { side: 0, squad: 0 },
                Position(from),
                Velocity(Vec2::ZERO),
                Health::full(1000),
                crate::conduct::Conduct::fighter(crate::conduct::Style::Cast, 128.0, from, 240.0),
            ))
            .id();
        let mate = app
            .world_mut()
            .spawn((
                Soldier { side: 0, squad: 1 },
                Position(from + Vec2::X * 30.0),
                Health::full(1000),
            ))
            .id();
        let enemy = app
            .world_mut()
            .spawn((
                Soldier { side: 1, squad: 0 },
                Position(from + Vec2::X * 60.0),
                Health::full(1000),
            ))
            .id();
        app.world_mut()
            .entity_mut(mage)
            .insert(Gathering::wand(Spell::IceShard, Vec2::X, enemy));
        for _ in 0..60 {
            tick(&mut app, 1.0 / 30.0);
        }
        assert!(!hurt(&app, mate), "a shard broke on its own side");
        assert!(hurt(&app, enemy), "the shard never reached the other side");
    }

    /// A player's shard goes by the rule a swing does, body by body: it lands
    /// on what a strike can name and flies past the rest.
    #[test]
    fn a_players_shard_lands_on_whom_a_swing_can() {
        use mmorpg_net::dim2::{Companion, Creature, Soldier};
        type Makes = fn(&mut EntityWorldMut);
        let kinds: [(&str, Makes, bool); 7] = [
            (
                "a player",
                |body| {
                    body.insert(PlayerId(8));
                },
                true,
            ),
            (
                "a companion",
                |body| {
                    body.insert(Companion {
                        owner: PlayerId(8),
                        slot: 0,
                    });
                },
                true,
            ),
            (
                "a creature",
                |body| {
                    body.insert(Beast::grown(Creature::Slime, 0, IVec2::ZERO, 0));
                },
                true,
            ),
            (
                "a villager",
                |body| {
                    body.insert(crate::villagers::Dweller(3));
                },
                false,
            ),
            (
                "a scout",
                |body| {
                    body.insert(crate::squads::Posted(
                        rareicon_world::squad::squads()[0].clone(),
                    ));
                },
                false,
            ),
            (
                "a soldier",
                |body| {
                    body.insert(Soldier { side: 0, squad: 0 });
                },
                false,
            ),
            (
                "a minion",
                |body| {
                    body.insert(mmorpg_net::dim2::Minion {
                        ground: rareicon_world::terrain::Footing::Grass,
                        owner: PlayerId(8),
                        risen: false,
                    });
                },
                false,
            ),
        ];
        for (kind, make, lands) in kinds {
            let mut app = arena();
            let from = open_line();
            let (_, caster) = wielder(app.world_mut(), from, 1000, wand());
            let mut body = app
                .world_mut()
                .spawn((Position(from + Vec2::X * 30.0), Health::full(1000)));
            make(&mut body);
            let body = body.id();
            let named = {
                let world = app.world();
                open_to_players(world.get(body), world.get(body), world.get(body))
            };
            assert_eq!(named.is_some(), lands, "{kind} by a swing's rule");
            app.world_mut().entity_mut(caster).insert(Gathering::wand(
                Spell::IceShard,
                Vec2::X,
                body,
            ));
            for _ in 0..60 {
                tick(&mut app, 1.0 / 30.0);
            }
            assert_eq!(hurt(&app, body), lands, "{kind} by a shard");
        }
    }

    /// A nova is its shards round the caster, each flying no further than
    /// the nova's reach.
    #[test]
    fn a_burst_looses_a_ring_of_short_shards() {
        let mut app = arena();
        let (_, who) = wielder(app.world_mut(), open_line(), 1000, wand());
        app.world_mut().entity_mut(who).insert((
            Gathering::wand(Spell::IceShard, Vec2::X, who),
            Burst {
                count: 8,
                reach: 40.0,
            },
        ));
        tick(&mut app, 1.0 / 30.0);
        let lefts: Vec<f32> = app
            .world_mut()
            .query::<&Bolt>()
            .iter(app.world())
            .map(|bolt| bolt.left)
            .collect();
        assert_eq!(lefts.len(), 8, "{lefts:?}");
        assert!(lefts.iter().all(|left| *left <= 40.0), "{lefts:?}");
        assert!(app.world().get::<Burst>(who).is_none(), "the burst stayed");
    }

    #[test]
    fn a_shard_is_loosed_on_the_move() {
        let mut app = arena();
        let (_, who) = wielder(app.world_mut(), open_line(), 1000, wand());
        app.world_mut().entity_mut(who).insert((
            Gathering {
                spell: Spell::IceShard,
                toward: Vec2::X,
                on: who,
                left: 0.0,
            },
            Velocity(Vec2::X * 40.0),
        ));
        tick(&mut app, 1.0 / 30.0);
        assert_eq!(shards(app.world_mut()), 1, "walking broke the shard off");
    }

    fn tick(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    fn gathered(app: &mut App, spell: Spell, on: Option<Entity>) -> Entity {
        let who = app
            .world_mut()
            .spawn((
                Position(Vec2::ZERO),
                Velocity(Vec2::ZERO),
                Health::full(1000),
            ))
            .id();
        app.world_mut().entity_mut(who).insert(Gathering {
            spell,
            toward: Vec2::X,
            on: on.unwrap_or(who),
            left: 0.0,
        });
        who
    }

    #[test]
    fn a_heal_mends_on_the_server() {
        let mut app = arena();
        let who = gathered(&mut app, Spell::Heal, None);
        app.world_mut().get_mut::<Health>(who).unwrap().current = 100;
        tick(&mut app, 0.05);
        assert_eq!(
            u32::from(app.world().get::<Health>(who).unwrap().current),
            100 + heal_mends()
        );
    }

    /// Mended by somebody else gets a body off the ground, as offline; mending
    /// itself is not how one gets up.
    #[test]
    fn a_heal_from_another_lifts_a_body_that_is_down() {
        let mut app = arena();
        let down = app
            .world_mut()
            .spawn((
                Position(Vec2::X),
                Health::full(1000),
                Downed::at(rareicon_world::WorldTime::default()),
            ))
            .id();
        gathered(&mut app, Spell::Heal, Some(down));
        tick(&mut app, 0.05);
        assert!(app.world().get::<Downed>(down).is_none(), "still down");

        let mut app = arena();
        let who = gathered(&mut app, Spell::Heal, None);
        app.world_mut()
            .entity_mut(who)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        tick(&mut app, 0.05);
        assert!(app.world().get::<Downed>(who).is_some(), "it got itself up");
    }

    #[test]
    fn a_body_that_goes_down_mid_gather_does_not_land_it() {
        let mut app = arena();
        let who = gathered(&mut app, Spell::Heal, None);
        app.world_mut().get_mut::<Health>(who).unwrap().current = 100;
        app.world_mut()
            .entity_mut(who)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        tick(&mut app, 0.05);
        assert_eq!(app.world().get::<Health>(who).unwrap().current, 100);
        assert!(app.world().get::<Gathering>(who).is_none());
    }

    #[test]
    fn a_downed_healer_gathers_nothing() {
        let (mut app, body) = a_healer(100);
        app.world_mut()
            .entity_mut(body)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        app.update();
        let world = app.world();
        assert!(world.get::<Gathering>(body).is_none());
        assert_eq!(world.get::<Mana>(body).unwrap().current, 450);
    }

    #[test]
    fn a_downed_paladin_does_not_lift_a_band_mate() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, heal);
        let band = app.world_mut().spawn_empty().id();
        let hurt = app
            .world_mut()
            .spawn((
                Health {
                    current: 50,
                    max: 350,
                },
                Position(Vec2::X),
                crate::band::InBand(band),
            ))
            .id();
        let paladin = app
            .world_mut()
            .spawn((
                Health {
                    current: 50,
                    max: 350,
                },
                Mana::full(450),
                Velocity(Vec2::ZERO),
                Position(Vec2::ZERO),
                crate::band::InBand(band),
                Heals::BY_MANA,
                Downed::at(rareicon_world::WorldTime::default()),
            ))
            .id();
        app.update();
        assert!(app.world().get::<Gathering>(paladin).is_none());
        assert!(app.world().get::<Gathering>(hurt).is_none());
    }

    #[test]
    fn a_shield_lends_health_and_armour_and_takes_back_what_it_lent() {
        let mut app = arena();
        let who = gathered(&mut app, Spell::HolyShield, None);
        tick(&mut app, 0.05);
        assert_eq!(
            u32::from(app.world().get::<Health>(who).unwrap().max),
            1000 + SHIELD_HEALTH
        );
        assert_eq!(
            u32::from(app.world().get::<Shielded>(who).unwrap().armor),
            shield_armor()
        );
        assert!(app.world().get::<Ward>(who).is_some());

        tick(&mut app, Spell::HolyShield.seconds() + 1.0);
        assert_eq!(app.world().get::<Health>(who).unwrap().max, 1000);
        assert!(app.world().get::<Shielded>(who).is_none());
    }

    #[test]
    fn a_shield_cast_on_oneself_heals_the_caster() {
        let mut app = arena();
        let who = gathered(&mut app, Spell::HolyShield, None);
        app.world_mut().get_mut::<Health>(who).unwrap().current = 500;
        tick(&mut app, 0.05);
        let health = *app.world().get::<Health>(who).unwrap();
        assert_eq!(
            u32::from(health.current),
            500 + SHIELD_HEALTH + rareicon_world::spells::shield_mends()
        );
        assert!(
            health.max - health.current < 500,
            "it is no less hurt than before"
        );
    }

    #[test]
    fn a_bolt_poisons_the_first_body_in_its_way() {
        let mut app = arena();
        let start = open_line();
        let who = gathered(&mut app, Spell::VenomBolt, None);
        app.world_mut().get_mut::<Position>(who).unwrap().0 = start;
        let victim = app
            .world_mut()
            .spawn((Position(start + Vec2::new(40.0, 0.0)), Health::full(1000)))
            .id();
        for _ in 0..60 {
            tick(&mut app, 1.0 / 30.0);
        }
        assert!(
            app.world().get::<Afflicted>(victim).is_some(),
            "the bolt missed"
        );
    }

    #[test]
    fn a_body_a_venom_bolt_finishes_is_its_casters_kill() {
        let mut app = arena();
        app.add_message::<crate::quests::Did>();
        let start = open_line();
        let who = gathered(&mut app, Spell::VenomBolt, None);
        app.world_mut().get_mut::<Position>(who).unwrap().0 = start;
        let link = app.world_mut().spawn_empty().id();
        app.world_mut().entity_mut(who).insert(ControlledBy {
            owner: link,
            lifetime: default(),
        });
        let victim = app
            .world_mut()
            .spawn((
                Position(start + Vec2::new(40.0, 0.0)),
                Health::full(1000),
                mmorpg_net::NpcId(rareicon_world::sheet::NpcId::of("poison-slime").0),
            ))
            .id();
        for _ in 0..60 {
            tick(&mut app, 1.0 / 30.0);
        }
        assert!(app.world().get::<Afflicted>(victim).is_some(), "it missed");
        app.world_mut().get_mut::<Health>(victim).unwrap().current = 1;
        app.world_mut().write_message(crate::combat::Landed {
            from: victim,
            on: victim,
            hurt: 50,
            venom: None,
            bleed: None,
        });
        tick(&mut app, 1.0 / 30.0);
        let mut did = app
            .world_mut()
            .resource_mut::<Messages<crate::quests::Did>>();
        let told: Vec<_> = did.drain().map(|did| (did.link, did.deed)).collect();
        let killed = rareicon_world::quests::Deed::Killed("poison-slime".into());
        assert_eq!(told, vec![(link, killed)]);
    }

    /// Venom keeps a town's peace as a shard does.
    #[test]
    fn venom_poisons_nobody_in_town() {
        let mut app = arena();
        gathered(&mut app, Spell::VenomBolt, None);
        let townsfolk = app
            .world_mut()
            .spawn((Position(Vec2::new(40.0, 0.0)), Health::full(1000)))
            .id();
        for _ in 0..60 {
            tick(&mut app, 1.0 / 30.0);
        }
        assert!(
            app.world().get::<Afflicted>(townsfolk).is_none(),
            "poisoned somebody in town"
        );
    }

    #[test]
    fn a_ward_turns_away_weak_venom() {
        let mut app = arena();
        let start = open_line();
        let who = gathered(&mut app, Spell::VenomBolt, None);
        app.world_mut().get_mut::<Position>(who).unwrap().0 = start;
        let victim = app
            .world_mut()
            .spawn((
                Position(start + Vec2::new(40.0, 0.0)),
                Health::full(1000),
                Ward(WARDED_AGAINST),
            ))
            .id();
        for _ in 0..60 {
            tick(&mut app, 1.0 / 30.0);
        }
        assert!(app.world().get::<Afflicted>(victim).is_none());
    }

    /// Left on, the cast is drawn again on every screen the caster later
    /// walks into; and the next one still has a number of its own.
    #[test]
    fn a_cast_comes_off_once_drawn_and_the_next_is_told_from_it() {
        let (mut app, body) = a_healer(100);
        app.add_systems(Update, (cool_down, release, put_down).chain().after(heal));
        tick(&mut app, 1.0 / 30.0);
        let first = *app.world().get::<Casting>(body).expect("it did not cast");
        assert_eq!(first.cast, 0);

        tick(&mut app, first.seconds + SHOWN_FOR);
        assert!(
            app.world().get::<Casting>(body).is_none(),
            "a heal long over is still being cast"
        );

        let mut next = None;
        for _ in 0..(Spell::Heal.cooldown() * 30.0) as u32 + 30 {
            app.world_mut().get_mut::<Health>(body).unwrap().current = 100;
            tick(&mut app, 1.0 / 30.0);
            next = next.or(app.world().get::<Casting>(body).copied());
        }
        assert_eq!(
            next.map(|cast| cast.cast),
            Some(1),
            "the next cast reads as the last"
        );
    }

    #[test]
    fn a_caster_who_moves_breaks_off() {
        let mut app = arena();
        let who = gathered(&mut app, Spell::Heal, None);
        app.world_mut().get_mut::<Gathering>(who).unwrap().left = 5.0;
        app.world_mut().get_mut::<Velocity>(who).unwrap().0 = Vec2::X;
        tick(&mut app, 0.05);
        assert!(app.world().get::<Gathering>(who).is_none());
    }

    #[test]
    fn a_friend_out_of_reach_is_refused_and_a_stranger_spell_on_one_too() {
        let caster = Entity::from_raw_u32(1).unwrap();
        let friend = Entity::from_raw_u32(2).unwrap();
        let named: HashMap<TargetId, (Entity, Vec2)> =
            [(TargetId::Player(2), (friend, Vec2::new(20.0, 0.0)))].into();
        let ask = |spell| CastRequest {
            spell,
            toward: Vec2::X,
            on: Some(TargetId::Player(2)),
        };
        assert_eq!(
            laid_on(ask(Spell::Heal), caster, Vec2::ZERO, &named),
            Some(friend)
        );
        assert_eq!(
            laid_on(ask(Spell::Heal), caster, Vec2::new(900.0, 0.0), &named),
            None
        );
        assert_eq!(
            laid_on(ask(Spell::VenomBolt), caster, Vec2::ZERO, &named),
            None
        );
    }
}
