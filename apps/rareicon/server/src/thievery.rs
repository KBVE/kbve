//! Thievery, ruled: a client's presses or nudges at a lock played back, and a
//! d20 thrown for a purse, by `rareicon_world::thievery` with what this end
//! knows and the client gets no say in -- the pick in the bag, the level in
//! the ledger, who stands in reach, whether the body is in stealth, and the
//! dice.
//!
//! A picked lock and a noticed hand are messages, [`LockPicked`] and
//! [`Noticed`]; what a door does about the one is the door's. A noticed hand
//! raises a cry, and the witness keeps the thief's face, not their name. In a
//! watched town the nearest of the watch weighs whether the thief is worth
//! running after; caught, they give back what they were seen to take
//! ([`Takings`]), are named in [`Warrants`] and, for a hand felt in a purse,
//! fined. A thief who got away is named only if a witness
//! knows their face again. Named, shops and gates shut to them, and the
//! street calls them out, until the name lapses.

use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Companion, Driven, Gathered, LiftPurse, PickLock, Position, REACH_SLACK, Sneak, Sneaking,
    Thieved, Wary,
};
use mmorpg_net::{GameChannel, NpcId, PlayerId};
use rareicon_world::estate::Town;
use rareicon_world::great_doors::DoorOpen;
use rareicon_world::interact::{Interaction, Target, granted};
use rareicon_world::items::{Item, Stack};
use rareicon_world::money::Purse;
use rareicon_world::thievery::{
    self, Lifted, Lock, LockPicked, MarkTier, Noticed, Outcome, PROFESSION, PickTier, Picked,
    Refusal, ThieveryPlugin as Rules, Wanted,
};

use crate::dice::Dice;
use crate::hours::Hours;
use crate::pack::Carrying;
use crate::payout::{Ledger, professions};
use crate::purse::{Purses, Till};
use crate::stow::{Beds, Picked as StorePicked, Shelves};
use crate::villagers::{Dweller, Lives};
use rareicon_world::transport::cart::CartPose;
use rareicon_world::watch::watching;

/// How often names lapse and the street looks up at a thief.
const LOOKS_EVERY: Duration = Duration::from_secs(1);

pub struct ThieveryPlugin;

impl Plugin for ThieveryPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<Rules>() {
            app.add_plugins(Rules);
        }
        app.init_resource::<Dice>()
            .init_resource::<Purses>()
            .init_resource::<Warrants>()
            .init_resource::<Takings>()
            .init_resource::<Cracked>()
            .add_systems(
                Update,
                (
                    kit_pick,
                    sneak,
                    hear_locks,
                    hear_lifts,
                    (raise_the_cry, give_chase),
                    mind_purses,
                    turn_away,
                    (call_out, post_wanted)
                        .chain()
                        .run_if(on_timer(LOOKS_EVERY)),
                )
                    .chain(),
            )
            .add_systems(
                FixedUpdate,
                pursue.in_set(crate::navigate::NavSet::Overrule),
            );
    }
}

/// When each player last earned anything by a lock, by this end's clock.
#[derive(Resource, Default)]
struct Cracked(HashMap<(Lock, u64), f32>);

impl Cracked {
    /// Whether opening `lock` earns `player` anything now, marking it as
    /// having: only a lock not lately opened by them does.
    fn pays(&mut self, lock: Lock, player: u64, now: f32) -> bool {
        self.0
            .retain(|_, when| now - *when < thievery::PAYS_AGAIN_SECS);
        if self.0.contains_key(&(lock, player)) {
            return false;
        }
        self.0.insert((lock, player), now);
        true
    }
}

/// One thief's name with one town's watch.
#[derive(Clone, Copy, Debug)]
struct Warrant {
    /// When it lapses, by this end's clock.
    until: f32,
    /// How many times the town has named them since it last lapsed.
    offences: u32,
    /// When the street may call them out next.
    called: f32,
}

/// A name as kept past the process: the time it has left, not when it lapses.
#[cfg_attr(feature = "sqlite", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(not(feature = "sqlite"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SavedWarrant {
    town: Town,
    player: u64,
    left: u32,
    offences: u32,
}

impl SavedWarrant {
    /// Whose name it is.
    #[cfg_attr(not(feature = "sqlite"), allow(dead_code))]
    pub(crate) fn player(&self) -> u64 {
        self.player
    }
}

/// Who each town's watch has named.
#[derive(Resource, Default, Debug)]
pub(crate) struct Warrants(HashMap<(Town, u64), Warrant>);

impl Warrants {
    /// `player` named by `town` again, as of `now`: how many times it has.
    pub(crate) fn name(&mut self, town: Town, player: u64, now: f32) -> u32 {
        let warrant = self.0.entry((town, player)).or_insert(Warrant {
            until: now,
            offences: 0,
            called: now + thievery::CALLED_EVERY,
        });
        warrant.until = now + thievery::WANTED_SECS;
        warrant.offences += 1;
        warrant.offences
    }

    /// How many times `town` has named `player` since the name last lapsed.
    pub(crate) fn offences(&self, town: Town, player: u64) -> u32 {
        self.0
            .get(&(town, player))
            .map_or(0, |warrant| warrant.offences)
    }

    /// Whether `town`'s watch has `player` named.
    pub(crate) fn names(&self, town: Town, player: u64) -> bool {
        self.0.contains_key(&(town, player))
    }

    /// The town whose name on `player` runs longest, and the seconds left on
    /// it.
    fn longest(&self, player: u64, now: f32) -> Option<(Town, f32)> {
        self.0
            .iter()
            .filter(|((_, named), _)| *named == player)
            .map(|((town, _), warrant)| (*town, warrant.until - now))
            .max_by(|(_, one), (_, two)| one.total_cmp(two))
    }

    /// Every name `keep` says outlives the process, with the seconds left on
    /// it counted up to `GRAIN`, so the list moves a few times a name.
    #[cfg_attr(not(feature = "sqlite"), allow(dead_code))]
    pub(crate) fn kept(&self, now: f32, keep: impl Fn(u64) -> bool) -> Vec<SavedWarrant> {
        const GRAIN: f32 = 30.0;
        let mut kept: Vec<SavedWarrant> = self
            .0
            .iter()
            .filter(|((_, player), _)| keep(*player))
            .map(|((town, player), warrant)| SavedWarrant {
                town: *town,
                player: *player,
                left: (((warrant.until - now) / GRAIN).ceil().max(1.0) * GRAIN) as u32,
                offences: warrant.offences,
            })
            .collect();
        kept.sort_by_key(|saved| (saved.player, saved.left, saved.offences));
        kept
    }

    /// Names kept by [`Self::kept`], put back as of `now`.
    #[cfg_attr(not(feature = "sqlite"), allow(dead_code))]
    pub(crate) fn lay_back(&mut self, saved: &[SavedWarrant], now: f32) {
        for warrant in saved {
            self.0.insert(
                (warrant.town, warrant.player),
                Warrant {
                    until: now + warrant.left as f32,
                    offences: warrant.offences,
                    called: now + thievery::CALLED_EVERY,
                },
            );
        }
    }

    /// Whether the watch whose sight `at` lies in has `player` named.
    pub(crate) fn names_at(&self, at: Vec2, player: u64) -> bool {
        !self.0.is_empty() && watching(at).is_some_and(|town| self.names(town, player))
    }
}

/// A shop that would not serve the player on `link`, the watch having named
/// them.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Shunned {
    pub(crate) link: Entity,
}

/// When a link's last attempt was ruled on, by this end's clock.
#[derive(Component)]
struct Lately(f32);

/// The driven body of a link, which works with its own bag.
type Hand = (
    Entity,
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Position,
    &'static mut Carrying,
);

type Hands<'w, 's> = Query<'w, 's, Hand, With<Driven>>;

/// Every villager's body, by its row, and whether they are minding their
/// purse.
type Marks<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static NpcId, &'static Position, Has<Wary>),
    (With<Dweller>, Without<Driven>),
>;

/// Every body that can see a hand at work: a villager, and the watch on its
/// beat. A scout at a thief's elbow saw it; a zone does not see.
type Seers<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Position),
    (
        Or<(With<Dweller>, With<crate::squads::Posted>)>,
        Without<Driven>,
        Without<mmorpg_net::dim2::Downed>,
    ),
>;

/// The body nearest `at` within `reach` of it that sees, walls counted.
fn nearest_seeing(seers: &Seers, at: Vec2, reach: f32, hours: &Hours) -> Option<Entity> {
    seers
        .iter()
        .filter(|(_, there)| rareicon_world::structures::within(at, there.0, reach, hours.0))
        .min_by(|(_, one), (_, two)| {
            one.0
                .distance_squared(at)
                .total_cmp(&two.0.distance_squared(at))
        })
        .map(|(body, ..)| body)
}

/// When a mark stops minding their purse, by this end's clock.
#[derive(Component)]
struct WaryUntil(f32);

/// The link's driven body, the player it plays for, where it stands and its
/// bag.
fn hand<'a>(hands: &'a mut Hands, link: Entity) -> Option<(Entity, u64, Vec2, Mut<'a, Carrying>)> {
    hands
        .iter_mut()
        .find(|(_, owner, ..)| owner.owner == link)
        .and_then(|(body, _, id, companion, at, bag)| {
            let player = companion
                .map(|companion| companion.owner.0)
                .or(id.map(|id| id.0))?;
            Some((body, player, at.0, bag))
        })
}

fn level(ledger: &Ledger, player: u64) -> u32 {
    bevy_skills::level_in(professions(), PROFESSION, ledger.xp(player, PROFESSION))
}

/// Whether `link` may claim `secs` of play now, marking it as having: no
/// link plays faster than this end's clock runs.
fn paced(
    commands: &mut Commands,
    link: Entity,
    lately: &mut Option<f32>,
    now: f32,
    secs: f32,
) -> bool {
    if lately.is_some_and(|lately| now - lately < secs) {
        return false;
    }
    *lately = Some(now);
    commands.entity(link).insert(Lately(now));
    true
}

fn tell(senders: &mut Query<&mut MessageSender<Thieved>>, link: Entity, outcome: Outcome) {
    if let Ok(mut sender) = senders.get_mut(link) {
        sender.send::<GameChannel>(Thieved(outcome));
    }
}

/// Experience and items paid for an attempt, told the way a gathering is.
fn pay(
    ledger: &mut Ledger,
    paid: &mut Query<&mut MessageSender<Gathered>>,
    link: Entity,
    player: u64,
    xp: u32,
    items: Vec<rareicon_world::yields::Item>,
    at: Vec2,
) {
    if xp == 0 && items.is_empty() {
        return;
    }
    let total = ledger.credit(player, PROFESSION, xp);
    if let Ok(mut sender) = paid.get_mut(link) {
        sender.send::<GameChannel>(Gathered {
            skill: PROFESSION.to_string(),
            xp,
            total,
            items,
            at,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn hear_locks(
    mut commands: Commands,
    time: Res<Time>,
    hours: Res<Hours>,
    doors: Query<&DoorOpen>,
    mut ledger: ResMut<Ledger>,
    mut dice: ResMut<Dice>,
    mut links: Query<(Entity, &mut MessageReceiver<PickLock>, Option<&Lately>)>,
    mut hands: Hands,
    mut senders: Query<&mut MessageSender<Thieved>>,
    mut paid: Query<&mut MessageSender<Gathered>>,
    mut picked: MessageWriter<LockPicked>,
    (beds, poses, mut shelves, mut stores, storeys): (
        Res<Beds>,
        Query<&CartPose>,
        Shelves,
        MessageWriter<StorePicked>,
        Query<&mmorpg_net::dim2::Storey>,
    ),
    (mut cracked, mut noticed, seers, hidden): (
        ResMut<Cracked>,
        MessageWriter<Noticed>,
        Seers,
        Query<(), With<Sneaking>>,
    ),
    mut takings: ResMut<Takings>,
) {
    let now = time.elapsed_secs();
    for (link, mut asks, lately) in links.iter_mut() {
        // Kept here as well as on the link: the link's is only written once
        // this run is over, and a batch of asks in one packet all read it.
        let mut lately = lately.map(|lately| lately.0);
        for ask in asks.receive() {
            let Some((body, player, at, mut bag)) = hand(&mut hands, link) else {
                continue;
            };
            let reached = match ask.lock {
                Lock::Door(door) => {
                    // A house door with nothing hung on it stands open at rest.
                    let (open, keyed) = doors
                        .iter()
                        .find(|state| state.door == door)
                        .map_or((true, false), |state| (state.open, state.lock.is_some()));
                    let door = Target::Door { door, open, keyed };
                    granted(Interaction::Lockpick, door, at, hours.0, REACH_SLACK)
                }
                Lock::Cart(cart) if !crate::stow::reaches(&poses, cart, at) => {
                    Err(Refusal::OutOfReach)
                }
                Lock::Shop(house) if !shelves.reaches(house, at) => Err(Refusal::OutOfReach),
                Lock::Vessel(vessel)
                    if !rareicon_world::vessel::reaches_in(
                        vessel,
                        at,
                        storeys.get(body).copied().unwrap_or_default(),
                    ) =>
                {
                    Err(Refusal::OutOfReach)
                }
                Lock::Cart(_) | Lock::Shop(_) | Lock::Vessel(_)
                    if !beds.locked_against(store_of(ask.lock), player) =>
                {
                    Err(Refusal::Unlocked)
                }
                Lock::Cart(_) | Lock::Shop(_) | Lock::Vessel(_) => Ok(()),
            };
            if let Err(why) = reached {
                tell(&mut senders, link, Outcome::Refused(why));
                continue;
            }
            let secs = ask.worked.claimed_secs();
            if !paced(&mut commands, link, &mut lately, now, secs) {
                tell(&mut senders, link, Outcome::Refused(Refusal::TooSoon));
                continue;
            }
            let tier = ask.lock.tier();
            let pick = PickTier::best(&bag.0, |held: &Stack| held.item.key());
            let ruled = thievery::work_lock(
                ask.lock.mechanism(),
                tier,
                ask.lock.seed(),
                pick,
                level(&ledger, player),
                &ask.worked,
                dice.roll(),
            );
            let (how, pick) = match (ruled, pick) {
                (Ok(how), Some(pick)) => (how, pick),
                (Err(why), _) => {
                    tell(&mut senders, link, Outcome::Refused(why));
                    continue;
                }
                (Ok(_), None) => continue,
            };
            match how {
                Picked::Slipped { broke: true, .. } => {
                    let snapped = pick.key();
                    bag.spend_one(|held| snapped.is_some() && held.item.key() == snapped);
                }
                Picked::Opened => {
                    let pays = cracked.pays(ask.lock, player, now);
                    let xp = if pays {
                        thievery::terms(tier.action()).xp_at(level(&ledger, player))
                    } else {
                        0
                    };
                    let copper = match ask.lock {
                        Lock::Shop(house) if pays => shelves.rob(link, house),
                        _ => 0,
                    };
                    let told = (copper > 0)
                        .then_some((
                            rareicon_world::items::item::COIN,
                            copper.min(u64::from(u16::MAX)) as u16,
                        ))
                        .into_iter()
                        .collect();
                    pay(&mut ledger, &mut paid, link, player, xp, told, at);
                    let sees = thievery::seen_within(hidden.contains(body));
                    if let Some(mark) = nearest_seeing(&seers, at, sees, &hours) {
                        noticed.write(Noticed {
                            thief: body,
                            mark,
                            felt: None,
                        });
                        if let Lock::Shop(house) = ask.lock
                            && copper > 0
                        {
                            takings
                                .0
                                .entry(body)
                                .or_default()
                                .push((Till::Shop(house), copper));
                        }
                    }
                    match ask.lock {
                        Lock::Door(door) => {
                            picked.write(LockPicked { door, by: body });
                        }
                        Lock::Cart(_) | Lock::Shop(_) | Lock::Vessel(_) => {
                            stores.write(StorePicked {
                                store: store_of(ask.lock),
                                link,
                                player,
                            });
                        }
                    }
                }
                Picked::Slipped { .. } | Picked::Left { .. } => {}
            }
            tell(&mut senders, link, Outcome::Lock(tier, pick, how));
        }
    }
}

/// The store a cart's, barrel's or shop's lock keeps shut.
fn store_of(lock: Lock) -> mmorpg_net::dim2::Store {
    use mmorpg_net::dim2::Store;
    match lock {
        Lock::Cart(cart) => Store::Cart(cart),
        Lock::Shop(house) => Store::Shop(house),
        Lock::Vessel(vessel) => Store::Vessel(vessel),
        // Never asked: a door keeps no store.
        Lock::Door(_) => Store::Shop(IVec2::MAX),
    }
}

/// Into stealth or out of it, on the body the link drives.
fn sneak(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<Sneak>)>,
    hands: Query<(Entity, &ControlledBy, Has<Sneaking>), With<Driven>>,
) {
    for (link, mut asks) in links.iter_mut() {
        for Sneak(wanted) in asks.receive() {
            let Some((body, _, sneaking)) = hands.iter().find(|(_, owner, _)| owner.owner == link)
            else {
                continue;
            };
            match (wanted, sneaking) {
                (true, false) => {
                    commands.entity(body).insert(Sneaking);
                }
                (false, true) => {
                    commands.entity(body).remove::<Sneaking>();
                }
                _ => {}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn hear_lifts(
    mut commands: Commands,
    time: Res<Time>,
    hours: Res<Hours>,
    mut ledger: ResMut<Ledger>,
    mut dice: ResMut<Dice>,
    mut links: Query<(Entity, &mut MessageReceiver<LiftPurse>, Option<&Lately>)>,
    mut hands: Hands,
    hidden: Query<(), With<Sneaking>>,
    dwellers: Marks,
    mut senders: Query<&mut MessageSender<Thieved>>,
    mut paid: Query<&mut MessageSender<Gathered>>,
    mut noticed: MessageWriter<Noticed>,
    mut purses: ResMut<Purses>,
    homes: Query<&Lives>,
    mut wallets: Query<(&ControlledBy, &mut Purse), Without<Companion>>,
    (mut spills, storeys): (
        MessageWriter<crate::lying::Spill>,
        Query<&mmorpg_net::dim2::Storey>,
    ),
) {
    let now = time.elapsed_secs();
    let reach = Interaction::Pickpocket.reach() + REACH_SLACK;
    for (link, mut asks, lately) in links.iter_mut() {
        // Kept here as well as on the link: the link's is only written once
        // this run is over, and a batch of asks in one packet all read it.
        let mut lately = lately.map(|lately| lately.0);
        for ask in asks.receive() {
            let Some((thief, player, at, mut bag)) = hand(&mut hands, link) else {
                continue;
            };
            let nearest = dwellers
                .iter()
                .filter(|(_, _, there, _)| {
                    rareicon_world::structures::within(at, there.0, reach, hours.0)
                })
                .min_by(|(_, _, one, _), (_, _, two, _)| {
                    one.0
                        .distance_squared(ask.at)
                        .total_cmp(&two.0.distance_squared(ask.at))
                });
            let Some((mark, npc, there, wary)) = nearest else {
                tell(&mut senders, link, Outcome::Refused(Refusal::OutOfReach));
                continue;
            };
            let npc = rareicon_world::sheet::NpcId(npc.0);
            let them = Target::Body {
                npc,
                at: there.0,
                wary,
            };
            if let Err(why) = granted(Interaction::Pickpocket, them, at, hours.0, REACH_SLACK) {
                tell(&mut senders, link, Outcome::Refused(why));
                continue;
            }
            let tier = MarkTier::of(npc);
            let terms = thievery::terms(tier.action());
            if !paced(
                &mut commands,
                link,
                &mut lately,
                now,
                terms.duration_ms as f32 / 1_000.0,
            ) {
                tell(&mut senders, link, Outcome::Refused(Refusal::TooSoon));
                continue;
            }
            let rolled = thievery::d20(dice.roll());
            let ruled =
                thievery::lift_purse(tier, level(&ledger, player), hidden.contains(thief), rolled);
            let (roll, lifted) = match ruled {
                Ok(ruled) => ruled,
                Err(why) => {
                    tell(&mut senders, link, Outcome::Refused(why));
                    continue;
                }
            };
            match lifted {
                Lifted::Took => {
                    let mut items = rareicon_world::yields::action(tier.action(), || dice.unit());
                    let household = homes
                        .get(mark)
                        .ok()
                        .map(|lives| Till::House(lives.0.home_key()));
                    let wallet = wallets.iter_mut().find(|(owner, _)| owner.owner == link);
                    let held = match (household, &wallet) {
                        (Some(till), Some(_)) => purses.coins(till),
                        _ => 0,
                    };
                    let copper = thievery::coins_lifted(&mut items, held);
                    if let (Some(till), Some((_, mut purse))) = (household, wallet)
                        && copper > 0
                        && purses.pay_out(till, copper)
                    {
                        purse.take(copper);
                    }
                    let storey = storeys
                        .get(thief)
                        .copied()
                        .unwrap_or_else(|_| rareicon_world::structures::storey_at(at));
                    for &(key, count) in &items {
                        let stack = Stack::new(Item::Thing(key), count);
                        crate::lying::bag_or_spill(&mut bag.0, stack, at, storey, &mut spills);
                    }
                    let mut told = items;
                    if copper > 0 {
                        told.push((
                            rareicon_world::items::item::COIN,
                            copper.min(u64::from(u16::MAX)) as u16,
                        ));
                    }
                    let xp = terms.xp_at(level(&ledger, player));
                    pay(&mut ledger, &mut paid, link, player, xp, told, at);
                }
                Lifted::Noticed => {
                    noticed.write(Noticed {
                        thief,
                        mark,
                        felt: Some(tier),
                    });
                }
                Lifted::Fumbled => {}
            }
            tell(&mut senders, link, Outcome::Purse(tier, roll, lifted));
        }
    }
}

/// A body a cry can be raised against: the link it is driven over, the
/// player it answers to and where it stands.
type Accused = (
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Position,
);

/// The player a body thieves for: its own, or its companion's owner.
fn thief_of(id: Option<&PlayerId>, companion: Option<&Companion>) -> Option<u64> {
    companion
        .map(|companion| companion.owner.0)
        .or(id.map(|id| id.0))
}

/// The thieves' faces a witness keeps, each with when it fades.
#[derive(Component, Debug, Default)]
pub(crate) struct Faces(Vec<(u64, f32)>);

impl Faces {
    fn keep(&mut self, player: u64, until: f32) {
        self.0.retain(|(kept, _)| *kept != player);
        self.0.push((player, until));
    }

    fn knows(&self, player: u64, now: f32) -> bool {
        self.0
            .iter()
            .any(|(kept, until)| *kept == player && now < *until)
    }
}

/// Each noticed hand cried out over the one who noticed it, who keeps the
/// thief's face. The town's watch knows the face too only if it has named it
/// before: a name is otherwise the watch's to take, by catching the thief --
/// see [`give_chase`].
fn raise_the_cry(
    mut commands: Commands,
    time: Res<Time>,
    mut noticed: MessageReader<Noticed>,
    accused: Query<Accused>,
    mut faces: Query<&mut Faces>,
    mut warrants: ResMut<Warrants>,
) {
    let now = time.elapsed_secs();
    for seen in noticed.read() {
        crate::villagers::say(&mut commands, seen.mark, thievery::CRY, now);
        let Ok((_, id, companion, at)) = accused.get(seen.thief) else {
            continue;
        };
        let Some(player) = thief_of(id, companion) else {
            continue;
        };
        if let Some(town) = watching(at.0)
            && warrants.names(town, player)
        {
            warrants.name(town, player, now);
        }
        let until = now + thievery::FACE_SECS;
        match faces.get_mut(seen.mark) {
            Ok(mut kept) => kept.keep(player, until),
            Err(_) => {
                let mut kept = Faces::default();
                kept.keep(player, until);
                commands.entity(seen.mark).try_insert(kept);
            }
        }
    }
}

/// What a thief was seen to take, and from whose till: given back if the
/// watch catches them, theirs to keep if it does not.
#[derive(Resource, Default, Debug)]
pub(crate) struct Takings(HashMap<Entity, Vec<(Till, u64)>>);

/// One of the watch running after a thief, and what it will take them for.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct Pursuing {
    thief: Entity,
    player: u64,
    town: Town,
    felt: Option<MarkTier>,
    /// Where it set off from, which the chase is leashed to.
    from: Vec2,
    /// When it gives up, by this end's clock.
    until: f32,
}

/// One of the watch who might answer a cry: up, on its beat and about
/// nothing else.
type Answering = (
    Entity,
    &'static Position,
    &'static mmorpg_net::Health,
    &'static crate::conduct::Conduct,
);

type FreeWatch = (
    With<crate::squads::Posted>,
    Without<Pursuing>,
    Without<mmorpg_net::dim2::Downed>,
    Without<crate::dormant::Dormant>,
);

/// Each cry in a watched town weighed by the nearest of its watch free to
/// answer, who runs after the thief if what was taken is worth the start
/// they have -- see [`thievery::Chase`]. One runner to a thief.
#[allow(clippy::too_many_arguments)]
fn give_chase(
    mut commands: Commands,
    time: Res<Time>,
    hours: Res<Hours>,
    mut noticed: MessageReader<Noticed>,
    accused: Query<Accused>,
    watch: Query<Answering, FreeWatch>,
    running: Query<&Pursuing>,
    warrants: Res<Warrants>,
    mut takings: ResMut<Takings>,
) {
    let now = time.elapsed_secs();
    let sight = rareicon_world::rule::sight_share(hours.0.clock());
    let mut sent: Vec<Entity> = Vec::new();
    for seen in noticed.read() {
        if sent.contains(&seen.thief) || running.iter().any(|run| run.thief == seen.thief) {
            continue;
        }
        let Ok((_, id, companion, at)) = accused.get(seen.thief) else {
            continue;
        };
        let (Some(town), Some(player)) = (watching(at.0), thief_of(id, companion)) else {
            takings.0.remove(&seen.thief);
            continue;
        };
        let Some((scout, from, ..)) = watch
            .iter()
            .filter(|(scout, ..)| !sent.contains(scout))
            .filter(|(_, there, health, conduct)| {
                !conduct.engaged()
                    && thievery::Chase {
                        felt: seen.felt,
                        offences: warrants.offences(town, player),
                        apart: there.0.distance(at.0),
                        health: f32::from(health.current) / f32::from(health.max.max(1)),
                        sight,
                    }
                    .worth_it()
            })
            .min_by(|(_, one, ..), (_, two, ..)| {
                one.0
                    .distance_squared(at.0)
                    .total_cmp(&two.0.distance_squared(at.0))
            })
        else {
            takings.0.remove(&seen.thief);
            continue;
        };
        sent.extend([scout, seen.thief]);
        commands.entity(scout).try_insert(Pursuing {
            thief: seen.thief,
            player,
            town,
            felt: seen.felt,
            from: from.0,
            until: now + thievery::CHASE_SECS,
        });
    }
}

/// Where a chased thief is, whether they are down or hidden, and whose link
/// pays their fine.
type Fleeing = (
    &'static Position,
    &'static ControlledBy,
    Has<mmorpg_net::dim2::Downed>,
    Has<Sneaking>,
);

/// One of the watch on a chase, and whether it is still on its feet.
type Running = (
    Entity,
    &'static Pursuing,
    &'static Position,
    &'static crate::conduct::Conduct,
    &'static mut crate::navigate::Navigating,
    Has<mmorpg_net::dim2::Downed>,
);

/// Each of the watch on a chase run after its thief, overruling its beat. A
/// hand laid on them, or them on the ground, is a catch: the town names them
/// and, for a purse, fines them. Out of sight, past the leash or out of
/// time, they got away, and are named only if a witness knows them again. A
/// creature at the scout comes first; the clock runs on while it fights.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pursue(
    mut commands: Commands,
    time: Res<Time>,
    asking: crate::navigate::Asking,
    mut runners: Query<Running>,
    fleeing: Query<Fleeing>,
    mut warrants: ResMut<Warrants>,
    mut purses: ResMut<Purses>,
    mut wallets: Query<(&ControlledBy, &mut Purse), Without<Companion>>,
    mut takings: ResMut<Takings>,
) {
    let now = time.elapsed_secs();
    let tick = asking.tick();
    for (scout, run, at, conduct, mut navigating, downed) in &mut runners {
        let Ok((there, by, down, hidden)) = fleeing.get(run.thief) else {
            takings.0.remove(&run.thief);
            commands.entity(scout).try_remove::<Pursuing>();
            continue;
        };
        if downed {
            takings.0.remove(&run.thief);
            commands.entity(scout).try_remove::<Pursuing>();
            continue;
        }
        let apart = at.0.distance(there.0);
        if down || apart <= thievery::REACH {
            let offences = warrants.name(run.town, run.player, now);
            let (mut returned, mut fined) = (0, 0);
            let taken = takings.0.remove(&run.thief).unwrap_or_default();
            if let Some((_, mut purse)) = wallets.iter_mut().find(|(on, _)| on.owner == by.owner) {
                for (till, copper) in taken {
                    let back = copper.min(purse.0);
                    if purse.pay(back) {
                        purses.pay_in(till, back);
                        returned += back;
                    }
                }
                if let Some(tier) = run.felt {
                    fined = thievery::fine(tier, offences).min(purse.0);
                    if purse.pay(fined) {
                        purses.pay_in(Till::Treasury(run.town), fined);
                    }
                }
            }
            crate::villagers::say(&mut commands, scout, thievery::caught(returned, fined), now);
            commands.entity(scout).try_remove::<Pursuing>();
            continue;
        }
        if now >= run.until
            || at.0.distance(run.from) > thievery::chase_leash()
            || apart > thievery::seen_within(hidden)
        {
            takings.0.remove(&run.thief);
            crate::villagers::say(&mut commands, scout, thievery::LOST, now);
            commands.entity(scout).try_remove::<Pursuing>();
            continue;
        }
        if conduct.engaged() {
            continue;
        }
        navigating.close(
            there.0,
            rareicon_world::sheet::RUN_SPEED,
            thievery::REACH * 0.5,
            tick,
        );
        navigating.after(run.thief);
    }
}

/// A shop's refusal said by whoever nearest sees the thief, or over the
/// thief when nobody does.
fn turn_away(
    mut commands: Commands,
    time: Res<Time>,
    hours: Res<Hours>,
    mut shunned: MessageReader<Shunned>,
    bodies: Query<(Entity, &ControlledBy, &Position), With<Driven>>,
    seers: Seers,
) {
    let now = time.elapsed_secs();
    // As far as anybody sees a thief: within talking reach alone, a scout a
    // stride past it left the thief to say their own refusal over their head.
    let reach = thievery::seen_within(false);
    for turned in shunned.read() {
        let Some((body, _, at)) = bodies.iter().find(|(_, by, _)| by.owner == turned.link) else {
            continue;
        };
        let speaker = nearest_seeing(&seers, at.0, reach, &hours).unwrap_or(body);
        crate::villagers::say(&mut commands, speaker, thievery::NOT_SERVED, now);
    }
}

/// A player's own driven body.
type OwnBody = (With<Driven>, Without<Companion>);

/// Every witness who keeps a face, and can see.
type Witnesses<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Position, &'static mut Faces),
    (Without<Driven>, Without<mmorpg_net::dim2::Downed>),
>;

/// Names that have run out lapse, and faces fade. A body named by the town
/// it walks in is called out by whoever is nearest, every so often; one not
/// named may be known again by a witness who kept their face, who names
/// them to the watch.
#[allow(clippy::too_many_arguments)]
fn call_out(
    mut commands: Commands,
    time: Res<Time>,
    hours: Res<Hours>,
    mut dice: ResMut<Dice>,
    mut warrants: ResMut<Warrants>,
    thieves: Query<(&PlayerId, &Position, Has<Sneaking>), OwnBody>,
    seers: Seers,
    mut witnesses: Witnesses,
) {
    let now = time.elapsed_secs();
    warrants.0.retain(|_, warrant| now < warrant.until);
    for (_, _, mut faces) in &mut witnesses {
        faces.0.retain(|(_, until)| now < *until);
    }
    for (id, at, hidden) in &thieves {
        let Some(town) = watching(at.0) else {
            continue;
        };
        if !warrants.names(town, id.0) {
            let sees = thievery::seen_within(hidden);
            let knower = witnesses.iter().find(|(_, there, faces)| {
                faces.knows(id.0, now)
                    && rareicon_world::structures::within(at.0, there.0, sees, hours.0)
            });
            if let Some((witness, ..)) = knower
                && dice.unit() < thievery::KNOWS_AGAIN
            {
                warrants.name(town, id.0, now);
                if let Some(warrant) = warrants.0.get_mut(&(town, id.0)) {
                    warrant.called = now + thievery::CALLED_EVERY;
                }
                crate::villagers::say(&mut commands, witness, thievery::CALLED_OUT, now);
            }
            continue;
        }
        let Some(warrant) = warrants.0.get_mut(&(town, id.0)) else {
            continue;
        };
        if now < warrant.called {
            continue;
        }
        if let Some(caller) = nearest_seeing(&seers, at.0, thievery::seen_within(false), &hours) {
            warrant.called = now + thievery::CALLED_EVERY;
            crate::villagers::say(&mut commands, caller, thievery::CALLED_OUT, now);
        }
    }
}

/// Each player's body shows the name that runs longest on them, or none.
fn post_wanted(
    mut commands: Commands,
    time: Res<Time>,
    warrants: Res<Warrants>,
    players: Query<(Entity, &PlayerId, Option<&Wanted>), Without<Companion>>,
) {
    let now = time.elapsed_secs();
    for (body, id, shown) in &players {
        let wanted = warrants
            .longest(id.0, now)
            .map(|(town, left)| Wanted::for_secs(id.0, town, left));
        if wanted.as_ref() == shown {
            continue;
        }
        match wanted {
            Some(wanted) => commands.entity(body).try_insert(wanted),
            None => commands.entity(body).try_remove::<Wanted>(),
        };
    }
}

/// A mark who felt a hand, or saw a lock picked, minds their purse a while,
/// then forgets.
fn mind_purses(
    mut commands: Commands,
    time: Res<Time>,
    mut noticed: MessageReader<Noticed>,
    minding: Query<(Entity, &WaryUntil)>,
) {
    let now = time.elapsed_secs();
    for felt in noticed.read() {
        commands
            .entity(felt.mark)
            .try_insert((Wary, WaryUntil(now + thievery::WARY_SECS)));
    }
    for (mark, until) in &minding {
        if now >= until.0 {
            commands.entity(mark).try_remove::<(Wary, WaryUntil)>();
        }
    }
}

/// `RAREICON_LOCKPICK=crude|iron|steel` puts that pick in each player's bag
/// as they arrive, once ItemDB has its row: a lock can be tried before any
/// pick is found in the world.
type Arrived = (Added<Carrying>, With<PlayerId>, Without<Companion>);

fn kit_pick(arrived: Query<&mut Carrying, Arrived>) {
    if arrived.is_empty() {
        return;
    }
    let Ok(asked) = std::env::var("RAREICON_LOCKPICK") else {
        return;
    };
    let Some(pick) = PickTier::ALL
        .into_iter()
        .find(|pick| pick.item().starts_with(asked.as_str()))
    else {
        warn!("RAREICON_LOCKPICK={asked} names no lockpick");
        return;
    };
    let Some(key) = pick.key() else {
        warn!("{} has no row in docs/itemdb yet", pick.item());
        return;
    };
    for mut bag in arrived {
        bag.take_in(Stack::new(Item::Thing(key), 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// A link cannot claim a game longer than its clock has run since the
    /// last one it was answered for.
    #[test]
    fn attempts_are_held_apart_by_what_they_claim() {
        let mut world = World::new();
        let link = world.spawn_empty().id();
        let last = |world: &mut World| {
            world
                .run_system_once(move |lately: Query<&Lately>| {
                    lately.get(link).ok().map(|lately| lately.0)
                })
                .unwrap()
        };
        let first = world
            .run_system_once(move |mut commands: Commands| {
                let mut lately = None;
                let first = paced(&mut commands, link, &mut lately, 10.0, 3.0);
                // A second ask in the same packet reads the same run's time.
                let batched = paced(&mut commands, link, &mut lately, 10.0, 3.0);
                (first, batched)
            })
            .unwrap();
        assert_eq!(first, (true, false), "a batch of asks was all answered");
        let mut lately = last(&mut world);
        let soon = world
            .run_system_once(move |mut commands: Commands| {
                paced(&mut commands, link, &mut lately, 11.0, 3.0)
            })
            .unwrap();
        assert!(!soon);
        let mut lately = last(&mut world);
        let later = world
            .run_system_once(move |mut commands: Commands| {
                paced(&mut commands, link, &mut lately, 14.0, 3.0)
            })
            .unwrap();
        assert!(later);
    }

    /// A mark who felt a hand minds their purse, and forgets in time.
    #[test]
    fn a_felt_hand_makes_a_mark_wary_for_a_while() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Noticed>()
            .add_systems(Update, mind_purses);
        let thief = app.world_mut().spawn_empty().id();
        let mark = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(Noticed {
            thief,
            mark,
            felt: None,
        });
        app.update();
        assert!(app.world().entity(mark).contains::<Wary>());
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(
                thievery::WARY_SECS + 1.0,
            ));
        app.update();
        assert!(!app.world().entity(mark).contains::<Wary>());
    }

    /// A lock pays its picker once, and again only once the clock has run,
    /// so it cannot be shut and picked for experience.
    #[test]
    fn a_lock_pays_a_picker_once_in_a_while() {
        let lock = Lock::Shop(IVec2::new(3, 4));
        let mut cracked = Cracked::default();
        assert!(cracked.pays(lock, 7, 10.0));
        assert!(!cracked.pays(lock, 7, 20.0), "shut and picked again");
        assert!(cracked.pays(lock, 8, 20.0), "another hand has it fresh");
        assert!(cracked.pays(lock, 7, 11.0 + thievery::PAYS_AGAIN_SECS));
    }

    /// A named player's body carries the name, in minutes, until it lapses.
    #[test]
    fn a_named_player_is_shown_wanted_until_the_name_lapses() {
        let town = Town::Region(IVec2::new(2, 3));
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Warrants>()
            .add_systems(Update, post_wanted);
        let body = app.world_mut().spawn((PlayerId(7), Driven)).id();
        app.world_mut()
            .resource_mut::<Warrants>()
            .name(town, 7, 0.0);
        app.update();
        let minutes = (thievery::WANTED_SECS / 60.0).ceil() as u16;
        assert_eq!(
            app.world().get::<Wanted>(body),
            Some(&Wanted {
                player: 7,
                town,
                minutes
            })
        );
        app.world_mut().resource_mut::<Warrants>().0.clear();
        app.update();
        assert!(app.world().get::<Wanted>(body).is_none());
    }

    /// A name kept past the process comes back with the time it had left.
    #[test]
    fn a_kept_name_comes_back_with_its_time_left() {
        let town = Town::Region(IVec2::new(2, 3));
        let mut warrants = Warrants::default();
        warrants.name(town, 7, 0.0);
        warrants.name(town, 7, 0.0);
        warrants.name(town, 9, 0.0);
        let kept = warrants.kept(100.0, |player| player == 7);
        assert_eq!(kept.len(), 1, "a keyless player's name is not kept");
        let mut again = Warrants::default();
        again.lay_back(&kept, 5.0);
        assert_eq!(again.offences(town, 7), 2);
        let (_, left) = again.longest(7, 5.0).unwrap();
        assert!(
            (left - (thievery::WANTED_SECS - 100.0)).abs() <= 30.0,
            "{left}"
        );
    }

    fn crying() -> (App, Town, Entity, Entity) {
        let post = *rareicon_world::watch::posts()
            .first()
            .expect("a watch post");
        let town = watching(post.lookout).expect("its own town");
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Warrants>()
            .init_resource::<Takings>()
            .init_resource::<Purses>()
            .add_message::<Noticed>()
            .add_systems(Update, raise_the_cry);
        let link = app.world_mut().spawn_empty().id();
        let thief = app
            .world_mut()
            .spawn((
                PlayerId(7),
                Position(post.lookout),
                Purse(1_000),
                ControlledBy {
                    owner: link,
                    lifetime: Default::default(),
                },
            ))
            .id();
        let mark = app.world_mut().spawn_empty().id();
        (app, town, thief, mark)
    }

    /// A cry in sight of a watch names nobody and fines nobody: the witness
    /// keeps a face, and the name is the watch's to take.
    #[test]
    fn a_cry_keeps_a_face_and_names_nobody() {
        let (mut app, town, thief, mark) = crying();
        app.world_mut().write_message(Noticed {
            thief,
            mark,
            felt: Some(MarkTier::Merchant),
        });
        app.update();
        assert!(!app.world().resource::<Warrants>().names(town, 7));
        assert_eq!(app.world().get::<Purse>(thief).unwrap().0, 1_000);
        assert!(app.world().get::<Faces>(mark).unwrap().knows(7, 1.0));
        let said = &app
            .world()
            .get::<mmorpg_net::dim2::Saying>(mark)
            .unwrap()
            .line;
        assert_eq!(said, thievery::CRY);
    }

    /// A thief the town has named already is known at the cry, and the name
    /// counts one more offence.
    #[test]
    fn a_named_thief_is_known_at_the_cry() {
        let (mut app, town, thief, mark) = crying();
        app.world_mut()
            .resource_mut::<Warrants>()
            .name(town, 7, 0.0);
        app.world_mut().write_message(Noticed {
            thief,
            mark,
            felt: None,
        });
        app.update();
        assert_eq!(app.world().resource::<Warrants>().offences(town, 7), 2);
    }

    /// One of the watch running after `thief` from `from`, which stands
    /// `tiles` off it.
    fn running(tiles: f32, felt: Option<MarkTier>) -> (World, Town, Entity, Entity) {
        let post = *rareicon_world::watch::posts()
            .first()
            .expect("a watch post");
        let town = watching(post.lookout).expect("its own town");
        let scout = rareicon_world::squad::squads()
            .into_iter()
            .next()
            .expect("some town has a squad");
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<Time<Fixed>>();
        world.init_resource::<Warrants>();
        world.init_resource::<Takings>();
        world.init_resource::<Purses>();
        let link = world.spawn_empty().id();
        let thief = world
            .spawn((
                PlayerId(7),
                Position(post.lookout),
                Purse(1_000),
                ControlledBy {
                    owner: link,
                    lifetime: Default::default(),
                },
            ))
            .id();
        let at = post.lookout + Vec2::X * tiles * rareicon_world::TILE_SIZE as f32;
        let runner = world
            .spawn((
                crate::squads::watch_of(&scout),
                crate::squads::Posted(scout),
                Position(at),
                Pursuing {
                    thief,
                    player: 7,
                    town,
                    felt,
                    from: at,
                    until: thievery::CHASE_SECS,
                },
            ))
            .id();
        (world, town, thief, runner)
    }

    /// A thief the watch lays a hand on is named, fined for the purse into
    /// the town's treasury, and the chase is over.
    #[test]
    fn a_thief_caught_is_named_and_fined() {
        let (mut world, town, thief, runner) = running(0.5, Some(MarkTier::Merchant));
        let before = world.resource_mut::<Purses>().coins(Till::Treasury(town));
        world.run_system_once(pursue).unwrap();
        let fined = thievery::fine(MarkTier::Merchant, 1);
        assert!(world.resource::<Warrants>().names(town, 7));
        assert_eq!(world.get::<Purse>(thief).unwrap().0, 1_000 - fined);
        assert_eq!(
            world.resource_mut::<Purses>().coins(Till::Treasury(town)),
            before + fined
        );
        assert!(!world.entity(runner).contains::<Pursuing>());
        let said = world.get::<mmorpg_net::dim2::Saying>(runner).unwrap();
        assert_eq!(*said, thievery::caught(0, fined).into());
    }

    /// A thief caught with a shop's copper on them gives it back to the
    /// shop's till before the fine; one who got away keeps it.
    #[test]
    fn a_thief_caught_gives_back_what_was_seen_taken() {
        let shop = Till::Shop(IVec2::new(3, 4));
        let (mut world, _, thief, runner) = running(0.5, None);
        world
            .resource_mut::<Takings>()
            .0
            .insert(thief, vec![(shop, 40)]);
        let before = world.resource_mut::<Purses>().coins(shop);
        world.run_system_once(pursue).unwrap();
        assert_eq!(world.get::<Purse>(thief).unwrap().0, 1_000 - 40);
        assert_eq!(world.resource_mut::<Purses>().coins(shop), before + 40);
        let said = world.get::<mmorpg_net::dim2::Saying>(runner).unwrap();
        assert_eq!(*said, thievery::caught(40, 0).into());
        assert!(world.resource::<Takings>().0.is_empty());

        let (mut world, _, thief, _) = running(0.5, None);
        world.get_mut::<Position>(thief).unwrap().0.x -= thievery::seen_within(false) * 2.0;
        world
            .resource_mut::<Takings>()
            .0
            .insert(thief, vec![(shop, 40)]);
        world.run_system_once(pursue).unwrap();
        assert_eq!(world.get::<Purse>(thief).unwrap().0, 1_000);
        assert!(world.resource::<Takings>().0.is_empty());
    }

    /// A thief a few tiles ahead is run after; one out of sight got away,
    /// and nobody has their name.
    #[test]
    fn a_thief_is_run_after_until_out_of_sight() {
        let (mut world, town, thief, runner) = running(4.0, None);
        world.run_system_once(pursue).unwrap();
        assert!(world.entity(runner).contains::<Pursuing>());
        let goal = world
            .get::<crate::navigate::Navigating>(runner)
            .unwrap()
            .goal()
            .expect("walked after the thief");
        assert_eq!(goal.at, world.get::<Position>(thief).unwrap().0);

        world.get_mut::<Position>(thief).unwrap().0.x -= thievery::seen_within(false) * 2.0;
        world.run_system_once(pursue).unwrap();
        assert!(!world.entity(runner).contains::<Pursuing>());
        assert!(!world.resource::<Warrants>().names(town, 7));
        let said = &world.get::<mmorpg_net::dim2::Saying>(runner).unwrap().line;
        assert_eq!(said, thievery::LOST);
    }

    /// A cry beside the watch sends a runner after a merchant's purse, and
    /// nobody after a commoner's from far off.
    #[test]
    fn the_watch_weighs_a_cry_before_running() {
        let cry = |tiles: f32, felt| {
            let (mut app, _, thief, mark) = crying();
            app.insert_resource(Hours(rareicon_world::WorldTime::from_days(1.5)))
                .add_systems(Update, give_chase);
            let scout = rareicon_world::squad::squads()
                .into_iter()
                .next()
                .expect("some town has a squad");
            let lookout = app.world().get::<Position>(thief).unwrap().0;
            let watch = app
                .world_mut()
                .spawn((
                    crate::squads::watch_of(&scout),
                    crate::squads::Posted(scout),
                    mmorpg_net::Health::full(100),
                    Position(lookout + Vec2::X * tiles * rareicon_world::TILE_SIZE as f32),
                ))
                .id();
            app.world_mut().write_message(Noticed { thief, mark, felt });
            app.update();
            app.world().entity(watch).contains::<Pursuing>()
        };
        assert!(cry(8.0, Some(MarkTier::Merchant)));
        assert!(!cry(10.0, Some(MarkTier::Commoner)));
    }

    /// A thief who got away is named in time by a witness who kept their
    /// face and sees it again; a faded face names nobody.
    #[test]
    fn a_kept_face_is_known_again() {
        let looks = |fades: f32| {
            let (mut app, town, thief, _) = crying();
            app.insert_resource(Hours(rareicon_world::WorldTime::from_days(1.5)))
                .init_resource::<Dice>()
                .add_systems(Update, call_out);
            let at = app.world().get::<Position>(thief).unwrap().0;
            app.world_mut().entity_mut(thief).insert(Driven);
            let mut faces = Faces::default();
            faces.keep(7, fades);
            let witness = app.world_mut().spawn((Position(at), faces)).id();
            for _ in 0..100 {
                app.update();
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_secs(1));
            }
            let named = app.world().resource::<Warrants>().names(town, 7);
            (
                named,
                app.world()
                    .get::<mmorpg_net::dim2::Saying>(witness)
                    .is_some(),
            )
        };
        assert_eq!(looks(thievery::FACE_SECS), (true, true));
        assert_eq!(looks(0.0), (false, false));
    }

    /// Out of any watch's sight there is a cry and nothing is remembered.
    #[test]
    fn beyond_the_watch_a_cry_is_all_there_is() {
        let (mut app, _, thief, mark) = crying();
        app.world_mut().get_mut::<Position>(thief).unwrap().0 = Vec2::splat(-1.0e7);
        app.world_mut().write_message(Noticed {
            thief,
            mark,
            felt: Some(MarkTier::Noble),
        });
        app.update();
        assert!(app.world().resource::<Warrants>().0.is_empty());
        assert_eq!(app.world().get::<Purse>(thief).unwrap().0, 1_000);
        assert!(app.world().get::<mmorpg_net::dim2::Saying>(mark).is_some());
    }

    /// A lock picked beside the watch is seen with no villager near, and a
    /// scout knocked down sees nothing.
    #[test]
    fn the_watch_on_its_beat_sees_a_hand_at_work() {
        let scout = rareicon_world::squad::squads()
            .into_iter()
            .next()
            .expect("some town has a squad");
        let at = scout.post.at;
        let mut world = World::new();
        world.insert_resource(Hours(rareicon_world::WorldTime::from_days(1.5)));
        let watch = world
            .spawn((crate::squads::Posted(scout), Position(at)))
            .id();
        let seen = |world: &mut World| {
            world
                .run_system_once(move |seers: Seers, hours: Res<Hours>| {
                    nearest_seeing(&seers, at, thievery::seen_within(false), &hours)
                })
                .unwrap()
        };

        assert_eq!(seen(&mut world), Some(watch));
        world.entity_mut(watch).insert(mmorpg_net::dim2::Downed::at(
            rareicon_world::WorldTime::default(),
        ));
        assert_eq!(seen(&mut world), None);
    }

    /// A stall's refusal is said by the scout a few tiles off, not by the
    /// thief over their own head.
    #[test]
    fn a_refusal_is_said_by_whoever_sees_the_thief() {
        let scout = rareicon_world::squad::squads()
            .into_iter()
            .next()
            .expect("some town has a squad");
        let at = scout.post.at;
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(Hours(rareicon_world::WorldTime::from_days(1.5)))
            .add_message::<Shunned>()
            .add_systems(Update, turn_away);
        let link = app.world_mut().spawn_empty().id();
        let thief = app
            .world_mut()
            .spawn((
                Driven,
                Position(at),
                ControlledBy {
                    owner: link,
                    lifetime: Default::default(),
                },
            ))
            .id();
        let tile = rareicon_world::TILE_SIZE as f32;
        let watch = app
            .world_mut()
            .spawn((
                crate::squads::Posted(scout),
                Position(at + Vec2::X * 5.0 * tile),
            ))
            .id();
        app.world_mut().write_message(Shunned { link });
        app.update();
        let said = |who| {
            app.world()
                .get::<mmorpg_net::dim2::Saying>(who)
                .map(|said| said.line.clone())
        };
        assert_eq!(said(watch).as_deref(), Some(thievery::NOT_SERVED));
        assert!(said(thief).is_none());
    }

    /// A name runs out on its own.
    #[test]
    fn a_name_lapses_with_the_clock() {
        let (mut app, town, ..) = crying();
        app.add_systems(Update, call_out).init_resource::<Dice>();
        app.insert_resource(Hours(rareicon_world::WorldTime::from_days(1.5)));
        app.world_mut()
            .resource_mut::<Warrants>()
            .name(town, 7, 0.0);
        app.update();
        assert!(app.world().resource::<Warrants>().names(town, 7));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(thievery::WANTED_SECS + 1.0));
        app.update();
        assert!(!app.world().resource::<Warrants>().names(town, 7));
    }

    /// What a client's menu offers, the server grants: online and hosted
    /// alike, since a hosted game is this same server in the client's
    /// process. The slack only ever widens what is granted.
    #[test]
    fn what_a_menu_offers_the_authority_grants() {
        use rareicon_world::great_doors::{DoorId, Hung};
        use rareicon_world::interact::interactions;
        let now = rareicon_world::WorldTime::from_days(1.5);
        let there = Vec2::new(4_000.0, 4_000.0);
        let hung = Hung {
            storey: 0,
            tile: IVec2::new(125, 125),
            along_x: true,
        };
        let mut targets = Vec::new();
        for wary in [false, true] {
            targets.push(Target::Body {
                npc: rareicon_world::sheet::NpcId::of("villager"),
                at: there,
                wary,
            });
        }
        for (open, keyed) in [(false, true), (false, false), (true, true)] {
            targets.push(Target::Door {
                door: DoorId::House(hung),
                open,
                keyed,
            });
        }
        let (low, high) = hung.bounds();
        for target in targets {
            let near = match target {
                Target::Body { at, .. } => at,
                Target::Door { .. } => (low + high) / 2.0,
            };
            for off in [0.0, 10.0, 30.0, 40.0, 60.0] {
                let from = near + Vec2::new(off, 4.0);
                let offered = interactions(target, from, now, 0.0);
                for act in [
                    Interaction::Talk,
                    Interaction::Pickpocket,
                    Interaction::Lockpick,
                ] {
                    let grants = granted(act, target, from, now, REACH_SLACK).is_ok();
                    assert!(
                        !offered.contains(&act) || grants,
                        "{act:?} offered at {off} from {target:?} and refused"
                    );
                    assert_eq!(
                        grants,
                        interactions(target, from, now, REACH_SLACK).contains(&act),
                    );
                }
            }
        }
    }

    /// The wire's word and the menu's reach as far as each other.
    #[test]
    fn a_word_reaches_as_far_on_the_wire_as_on_the_menu() {
        assert_eq!(
            mmorpg_net::dim2::Deed::Talk.reach(),
            Interaction::Talk.reach()
        );
    }

    #[test]
    fn credit_adds_to_the_whole() {
        let mut ledger = Ledger::default();
        assert_eq!(ledger.credit(7, PROFESSION, 12), 12);
        assert_eq!(ledger.credit(7, PROFESSION, 3), 15);
        assert_eq!(ledger.xp(7, PROFESSION), 15);
    }
}
