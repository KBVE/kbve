//! What each body carries and wears. The server's: a client asks to drink or
//! to trade with another player, and is told what its bodies carry after.
//! Putting a garment on or taking one off is a move between stores, so it is
//! ruled with them in `stow`.

use std::collections::HashMap;

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Bagged, Companion, Held, Offered, Position, Sip, TradeAnswer, TradeOffer, Wearing,
};
use mmorpg_net::{Energy, GameChannel, Health, Mana, Outfit, PlayerId, Rage, TargetId};
use rareicon_world::items::{
    Heap, ItemKey, OFFER_LASTS, Pack, Stack, Wardrobe, burns, cooldown, cures, in_hand_reach,
    kit_bag, kit_companion, kit_worn, lingers, restores, rouses, sharpens, shields,
};
use rareicon_world::sheet::SCALE;
use rareicon_world::wear::Where;

pub struct PackPlugin;

impl Plugin for PackPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ledger>()
            .add_observer(take_effect)
            .add_systems(Update, kit_out)
            .add_systems(
                FixedUpdate,
                (
                    cool_sips,
                    hear_sips,
                    hear_offers,
                    hear_answers,
                    lapse_offers,
                    stamp,
                    stamp_bags,
                    tell_bags,
                )
                    .chain(),
            );
    }
}

/// A body's bag.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Carrying(pub Pack<Stack>);

/// Seconds until a body can drink again; gone once it can.
#[derive(Component, Debug)]
pub(crate) struct Sipped(pub(crate) f32);

/// Every body's, whoever steers it, so a body nobody steers is let drink
/// again too.
fn cool_sips(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut sipped: Query<(Entity, &mut Sipped)>,
) {
    for (who, mut sipped) in &mut sipped {
        sipped.0 -= time.delta_secs();
        if sipped.0 <= 0.0 {
            commands.entity(who).remove::<Sipped>();
        }
    }
}

/// Swallows one of what is in `square` of `body`'s bag. Whoever asks -- a
/// player's sip or bite, or a body looking after itself -- it does the same.
pub(crate) fn sip(
    commands: &mut Commands,
    body: Entity,
    bag: &mut Pack<Stack>,
    square: usize,
    health: &mut Health,
    energy: Option<&mut Energy>,
) -> bool {
    let Some(which) = spend(bag, square) else {
        return false;
    };
    dose(commands, body, which, health, energy);
    true
}

/// One of what is in `square` of `bag` taken out to be swallowed: what it was.
pub(crate) fn spend(bag: &mut Pack<Stack>, square: usize) -> Option<ItemKey> {
    let held = bag.slots.get(square).copied().flatten()?;
    let which = held.item.swallowed()?;
    bag.slots[square] = (held.count > 1).then_some(Stack {
        count: held.count - 1,
        ..held
    });
    Some(which)
}

/// `which` gone down `body`, whoever's bag it came out of: its health and
/// energy back, the wait before another, and all else it does.
pub(crate) fn dose(
    commands: &mut Commands,
    body: Entity,
    which: ItemKey,
    health: &mut Health,
    energy: Option<&mut Energy>,
) {
    let (back_health, back_energy) = restores(which);
    health.restore(back_health * SCALE);
    if let Some(energy) = energy {
        energy.restore((back_energy * SCALE).min(u32::from(u16::MAX)) as u16);
    }
    commands.entity(body).insert(Sipped(cooldown(which)));
    if let Some((per_second, lasts)) = lingers(which) {
        commands
            .entity(body)
            .insert(crate::vitals::Fed::new(per_second, lasts));
    }
    commands.trigger(Swallowed { body, which });
}

/// A drink gone down `body`, for what it does past the pools handed to
/// [`dose`].
#[derive(EntityEvent, Debug, Clone, Copy)]
pub(crate) struct Swallowed {
    #[event_target]
    pub(crate) body: Entity,
    pub(crate) which: ItemKey,
}

/// What a swallowed drink works on.
type Dosed = (
    &'static mut Health,
    Option<&'static mut Mana>,
    Option<&'static mut Rage>,
    Option<&'static mut crate::vitals::Fury>,
    Option<&'static mut crate::vitals::Temper>,
    Option<&'static mut crate::spells::Shielded>,
    Option<&'static mut mmorpg_net::dim2::Afflicted>,
);

fn take_effect(drunk: On<Swallowed>, mut commands: Commands, mut bodies: Query<Dosed>) {
    let Ok((mut health, mana, rage, fury, temper, shielded, afflicted)) =
        bodies.get_mut(drunk.body)
    else {
        return;
    };
    let (back_mana, back_rage) = rouses(drunk.which);
    if back_mana > 0
        && let Some(mut mana) = mana
    {
        mana.restore((back_mana * SCALE).min(u32::from(u16::MAX)) as u16);
    }
    if back_rage > 0 {
        let by = (back_rage * SCALE).min(u32::from(u16::MAX)) as u16;
        crate::vitals::fill(rage, fury, by);
        // Spent in the fight it was drunk for, not cooled off before one.
        if let Some(mut temper) = temper {
            temper.since = 0.0;
        }
    }
    let cured = cures(drunk.which) && afflicted.is_some();
    if cured {
        commands
            .entity(drunk.body)
            .remove::<mmorpg_net::dim2::Afflicted>();
    }
    if let Some((points, lasts)) = sharpens(drunk.which) {
        commands
            .entity(drunk.body)
            .insert(crate::combat::Sharpened { points, lasts });
    }
    if shields(drunk.which) {
        crate::spells::bless(
            &mut commands,
            drunk.body,
            &mut health,
            shielded,
            afflicted.filter(|_| !cured),
        );
    }
}

/// What a body holds in its hands, for a rule that asks; a body nothing has
/// dressed holds the starting kit's.
pub fn hands(wearing: Option<&Wearing>) -> Held {
    match wearing {
        Some(wearing) => Held::of(&wearing.0),
        None => Held::of(&Wardrobe::of(kit_worn(0))),
    }
}

/// A body the tick it is given an outfit, before it has a bag.
type Undressed = (Added<Outfit>, Without<Carrying>);

/// What kitting a body out asks of it.
type Arriving = (
    Entity,
    &'static Outfit,
    Has<PlayerId>,
    Has<Companion>,
    Has<Wearing>,
);

/// Every body that walks gets the starting kit the moment it has an outfit:
/// the character's bag for a player's own body, a companion's drinks for
/// every other, and clothes and tools by its
/// outfit unless it came dressed -- a villager or a crewman in what their row
/// wears is never stripped to the starting clothes. Tried rather than put on,
/// since a body may be gone again before it lands: a place's people go with
/// the place.
pub(crate) fn kit_out(mut commands: Commands, arrived: Query<Arriving, Undressed>) {
    for (body, outfit, player, companion, dressed) in arrived.iter() {
        // A villager or a crewman was handed a player's hoe, wand and runes,
        // which nothing it does reads: the first rule that read a bag's
        // runes would have found every villager armed.
        let bag = match player && !companion {
            true => kit_bag(),
            false => kit_companion(),
        };
        let mut body = commands.entity(body);
        body.try_insert(Carrying(bag));
        if !dressed {
            body.try_insert(Wearing(Wardrobe::of(kit_worn(usize::from(outfit.0)))));
        }
    }
}

pub(crate) fn named(id: Option<&PlayerId>, companion: Option<&Companion>) -> Option<TargetId> {
    match (id, companion) {
        (_, Some(companion)) => Some(TargetId::Companion {
            owner: companion.owner.0,
            slot: companion.slot,
        }),
        (Some(id), None) => Some(TargetId::Player(id.0)),
        (None, None) => None,
    }
}

/// What a request needs of the body it names.
type Owned = (
    Entity,
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static mut Carrying,
);

fn owns(
    link: Entity,
    body: TargetId,
) -> impl Fn(&(Entity, &ControlledBy, Option<&PlayerId>, Option<&Companion>)) -> bool {
    move |(_, owner, id, companion)| owner.owner == link && named(*id, *companion) == Some(body)
}

/// Whether what is in `square` is a flask with nothing in reach to break on,
/// which is kept rather than given up to the air.
fn thrown_at_nothing(
    bag: &Pack<Stack>,
    square: usize,
    from: Vec2,
    creatures: &Query<crate::combat::Burnable>,
) -> bool {
    bag.slots
        .get(square)
        .copied()
        .flatten()
        .and_then(|held| held.item.swallowed())
        .is_some_and(|which| burns(which).is_some())
        && crate::combat::burnt_by_flask(from, creatures).is_empty()
}

/// A body asking to drink, by its name on the wire.
type Sipping = (
    Owned,
    &'static mut Health,
    Option<&'static mut Energy>,
    Has<Sipped>,
    &'static Position,
);

fn hear_sips(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<Sip>)>,
    mut bodies: Query<Sipping, Without<mmorpg_net::dim2::Beast>>,
    creatures: Query<crate::combat::Burnable>,
) {
    for (link, mut asks) in links.iter_mut() {
        for ask in asks.receive() {
            let mine = owns(link, ask.body);
            let Some(((body, .., mut bag), mut health, energy, sipped, at)) = bodies
                .iter_mut()
                .find(|((who, owner, id, companion, _), ..)| mine(&(*who, owner, *id, *companion)))
            else {
                continue;
            };
            // Told again as it stands: the client drank before it asked.
            let square = usize::from(ask.square);
            if health.is_dead() || sipped || thrown_at_nothing(&bag.0, square, at.0, &creatures) {
                bag.set_changed();
                continue;
            }
            if !sip(
                &mut commands,
                body,
                &mut bag.0,
                square,
                &mut health,
                energy.map(Mut::into_inner),
            ) {
                bag.set_changed();
            }
        }
    }
}

/// Why a request between bags moved nothing.
#[derive(Debug, PartialEq, Eq)]
enum Refused {
    /// A body it names is not the asker's.
    NotYours,
    /// A body it names is not there, or the square does not hold what it says.
    NotThere,
    /// The two bodies stand too far apart.
    OutOfReach,
    /// The receiving bag has no room.
    NoRoom,
    /// Nothing is offered to the asker by that player.
    NoOffer,
    /// A body handing to itself, or a player offering to themselves.
    Yourself,
}

/// Every bag, whose it is and where it stands.
type Holder = (
    Entity,
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Position,
    &'static mut Carrying,
);

/// Bags for a rule that moves things between them.
type Bags<'w, 's> = Query<'w, 's, Holder>;

/// The body `body` names, if it stands, and the link that owns it.
fn find(bags: &Bags, body: TargetId) -> Option<(Entity, Entity, Vec2)> {
    bags.iter()
        .find(|(_, _, id, companion, ..)| named(*id, *companion) == Some(body))
        .map(|(who, owner, _, _, at, _)| (who, owner.owner, at.0))
}

/// The player a body belongs to.
fn whose(body: TargetId) -> Option<u64> {
    match body {
        TargetId::Player(id) | TargetId::Companion { owner: id, .. } => Some(id),
        _ => None,
    }
}

/// What `square` of `who`'s bag holds, `count` of it, if it holds that many.
fn portion(bags: &Bags, who: Entity, square: usize, count: u16) -> Option<Stack> {
    let (.., bag) = bags.get(who).ok()?;
    let mut stack = bag.slots.get(square).copied().flatten()?;
    if count == 0 || stack.count() < count {
        return None;
    }
    stack.set_count(count);
    Some(stack)
}

/// Moves `count` of `square` from one bag to another, all or nothing.
fn hand(bags: &mut Bags, from: Entity, to: Entity, square: usize, count: u16) -> bool {
    let Ok([(.., mut giving), (.., mut taking)]) = bags.get_many_mut([from, to]) else {
        return false;
    };
    giving.0.pass(square, count, &mut taking.0)
}

/// An offer to another player, waiting on their answer. Nothing has moved:
/// it is checked again when taken.
#[derive(Debug)]
struct Pending {
    /// The offerer's link, so a body that changes hands withdraws it.
    link: Entity,
    /// Whose bag it would leave.
    body: TargetId,
    /// The player offered it.
    to: u64,
    /// Which square of `body`'s bag.
    square: usize,
    /// What and how many, as offered.
    stack: Stack,
    /// Seconds before it lapses.
    left: f32,
}

/// Every standing offer, one per offering player: a new one replaces the last.
#[derive(Resource, Debug, Default)]
struct Ledger(HashMap<u64, Pending>);

/// A player's own body, by their id.
fn character(bags: &Bags, player: u64) -> Option<(Entity, Entity, Vec2)> {
    find(bags, TargetId::Player(player))
}

/// The player whose own body `link` drives.
fn player_of(bags: &Bags, link: Entity) -> Option<u64> {
    bags.iter()
        .find(|(_, owner, id, companion, ..)| {
            owner.owner == link && id.is_some() && companion.is_none()
        })
        .and_then(|(_, _, id, ..)| id.map(|id| id.0))
}

/// Who an offer has to be told to.
type Told = (Entity, Offered);

fn offer(
    link: Entity,
    ask: TradeOffer,
    bags: &Bags,
    ledger: &mut Ledger,
) -> Result<Vec<Told>, Refused> {
    let (giver, giver_link, giver_at) = find(bags, ask.body).ok_or(Refused::NotThere)?;
    if giver_link != link {
        return Err(Refused::NotYours);
    }
    let from = whose(ask.body).ok_or(Refused::NotThere)?;
    if ask.to == from {
        return Err(Refused::Yourself);
    }
    let (_, taker_link, taker_at) = character(bags, ask.to).ok_or(Refused::NotThere)?;
    if !in_hand_reach(giver_at, taker_at) {
        return Err(Refused::OutOfReach);
    }
    let square = usize::from(ask.square);
    let stack = portion(bags, giver, square, ask.count).ok_or(Refused::NotThere)?;
    let mut told = vec![(
        taker_link,
        Offered {
            from,
            stack: Some(stack),
        },
    )];
    let replaced = ledger.0.insert(
        from,
        Pending {
            link,
            body: ask.body,
            to: ask.to,
            square,
            stack,
            left: OFFER_LASTS,
        },
    );
    // The one it replaced was somebody else's to answer, and is gone.
    if let Some(replaced) = replaced.filter(|replaced| replaced.to != ask.to)
        && let Some((_, was_told, _)) = character(bags, replaced.to)
    {
        told.push((was_told, Offered { from, stack: None }));
    }
    Ok(told)
}

/// Taking an offer moves it only if it still stands: the offer leaves the
/// ledger first, so a second answer finds nothing, and both bags are checked
/// again before anything moves.
fn answer(
    link: Entity,
    ask: TradeAnswer,
    bags: &mut Bags,
    ledger: &mut Ledger,
) -> Result<(), Refused> {
    let me = player_of(bags, link).ok_or(Refused::NotThere)?;
    if ledger
        .0
        .get(&ask.from)
        .is_none_or(|pending| pending.to != me)
    {
        return Err(Refused::NoOffer);
    }
    let pending = ledger.0.remove(&ask.from).ok_or(Refused::NoOffer)?;
    if !ask.accept {
        return Ok(());
    }
    let (giver, giver_link, giver_at) = find(bags, pending.body).ok_or(Refused::NotThere)?;
    let (taker, _, taker_at) = character(bags, me).ok_or(Refused::NotThere)?;
    if giver_link != pending.link {
        return Err(Refused::NotYours);
    }
    if !in_hand_reach(giver_at, taker_at) {
        return Err(Refused::OutOfReach);
    }
    let still = bags
        .get(giver)
        .is_ok_and(|(.., bag)| bag.holds(pending.square, &pending.stack));
    if !still {
        return Err(Refused::NotThere);
    }
    match hand(bags, giver, taker, pending.square, pending.stack.count) {
        true => Ok(()),
        false => Err(Refused::NoRoom),
    }
}

/// Drops every offer that has run out, whose offerer let go of the body or
/// walked out of reach, or whose taker left; and says who to tell.
fn lapse(step: f32, bags: &Bags, ledger: &mut Ledger) -> Vec<Told> {
    let mut gone = Vec::new();
    ledger.0.retain(|from, pending| {
        pending.left -= step;
        let giver = find(bags, pending.body);
        let taker = character(bags, pending.to);
        let stands = pending.left > 0.0
            && giver.is_some_and(|(_, link, _)| link == pending.link)
            && match (giver, taker) {
                (Some((.., giver_at)), Some((.., taker_at))) => in_hand_reach(giver_at, taker_at),
                _ => false,
            };
        if !stands && let Some((_, taker_link, _)) = taker {
            gone.push((
                taker_link,
                Offered {
                    from: *from,
                    stack: None,
                },
            ));
        }
        stands
    });
    gone
}

fn hear_offers(
    mut links: Query<(Entity, &mut MessageReceiver<TradeOffer>)>,
    bags: Bags,
    mut ledger: ResMut<Ledger>,
    mut senders: Query<&mut MessageSender<Offered>>,
) {
    for (link, mut asks) in links.iter_mut() {
        for ask in asks.receive() {
            match offer(link, ask, &bags, &mut ledger) {
                Ok(told) => {
                    for (to, offered) in told {
                        if let Ok(mut sender) = senders.get_mut(to) {
                            sender.send::<GameChannel>(offered);
                        }
                    }
                }
                Err(refused) => debug!("pack: an offer was refused: {refused:?}"),
            }
        }
    }
}

fn hear_answers(
    mut links: Query<(Entity, &mut MessageReceiver<TradeAnswer>)>,
    mut bags: Bags,
    mut ledger: ResMut<Ledger>,
    mut senders: Query<&mut MessageSender<Offered>>,
) {
    for (link, mut asks) in links.iter_mut() {
        for ask in asks.receive() {
            if let Err(refused) = answer(link, ask, &mut bags, &mut ledger) {
                debug!("pack: a trade was refused: {refused:?}");
            }
            // Answered or not, nothing of that offer is left to show.
            if let Ok(mut sender) = senders.get_mut(link) {
                sender.send::<GameChannel>(Offered {
                    from: ask.from,
                    stack: None,
                });
            }
        }
    }
}

fn lapse_offers(
    time: Res<Time<Fixed>>,
    bags: Bags,
    mut ledger: ResMut<Ledger>,
    mut senders: Query<&mut MessageSender<Offered>>,
) {
    if ledger.0.is_empty() {
        return;
    }
    for (to, offered) in lapse(time.delta_secs(), &bags, &mut ledger) {
        if let Ok(mut sender) = senders.get_mut(to) {
            sender.send::<GameChannel>(offered);
        }
    }
}

/// What a body is dressed in starts wearing by the clock the tick it is
/// first worn here. Nothing is ticked after: what it has worn is read off the
/// stamp, here and on every screen, and settled only as it moves.
fn stamp(
    hours: Option<Res<crate::hours::Hours>>,
    mut bodies: Query<&mut Wearing, Changed<Wearing>>,
) {
    let now = crate::combat::now_of(hours.as_deref());
    for mut wearing in &mut bodies {
        if wearing.0.unstamped() {
            wearing.0.stamp(now);
        }
    }
}

/// How often every bag is looked over for what has turned in it: a world
/// hour, a minute of play.
const LOOKED_OVER: f64 = rareicon_world::clock::DAY_SECONDS / 24.0;

/// Whatever comes into a bag new starts its clock the tick it is first seen
/// here, as a garment put on does. Once a world hour every bag is looked
/// over and what has turned in it turns, so meat rots in a pack nobody opens;
/// it is read off stamps, a square at a time, and only a bag where something
/// started or turned is touched and told again.
#[allow(
    clippy::type_complexity,
    reason = "the bags that changed, and every bag, the one component twice"
)]
fn stamp_bags(
    hours: Option<Res<crate::hours::Hours>>,
    mut looked: Local<f64>,
    mut bags: ParamSet<(
        Query<&mut Carrying, Changed<Carrying>>,
        Query<&mut Carrying>,
    )>,
) {
    let now = crate::combat::now_of(hours.as_deref());
    let unstamped = |held: &Stack| held.worn.since == 0 && held.wear().is_some();
    for mut bag in &mut bags.p0() {
        if bag.slots.iter().flatten().any(unstamped) {
            for held in bag.0.slots.iter_mut().flatten() {
                if unstamped(held) {
                    held.settle(Where::Open, now);
                }
            }
        }
    }
    if (now.elapsed - *looked).abs() < LOOKED_OVER {
        return;
    }
    *looked = now.elapsed;
    for mut bag in &mut bags.p1() {
        spoil(&mut bag, now);
    }
}

/// What has turned in `bag` by `now` turned, the bag touched only if
/// anything has.
pub(crate) fn spoil(bag: &mut Mut<Carrying>, now: rareicon_world::WorldTime) {
    if bag
        .slots
        .iter()
        .flatten()
        .any(|held| held.ruined(Where::Open, now))
    {
        bag.0.spoil(Where::Open, now);
    }
}

/// A bag that changed, and whose it is.
type BagChanged = (
    &'static Carrying,
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
);

/// Tells each client what its bodies carry, when that changes.
fn tell_bags(
    bags: Query<BagChanged, Changed<Carrying>>,
    mut senders: Query<&mut MessageSender<Bagged>>,
) {
    for (bag, owner, id, companion) in bags.iter() {
        let (Some(body), Ok(mut sender)) = (named(id, companion), senders.get_mut(owner.owner))
        else {
            continue;
        };
        sender.send::<GameChannel>(Bagged {
            body,
            slots: bag.slots.to_vec(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::items::{HOE, Item, WOODEN};

    use bevy::ecs::system::RunSystemOnce;
    use rareicon_world::items::{BAG_SLOTS, DRINKS, HAND_REACH, Slot};
    use rareicon_world::spells::Spell;

    /// A body that came dressed keeps its clothes and gets its bag; one that
    /// came bare is put in the starting clothes.
    #[test]
    fn a_body_that_came_dressed_keeps_its_clothes() {
        let mut world = World::new();
        let row = rareicon_world::items::worn_by(rareicon_world::sheet::NpcId::of("smith"));
        let dressed = world
            .spawn((Outfit(3), Wearing(Wardrobe::of(row.clone()))))
            .id();
        let bare = world.spawn(Outfit(3)).id();
        world.run_system_once(kit_out).unwrap();
        world.flush();
        assert_eq!(world.get::<Wearing>(dressed).unwrap().0.kit, row);
        let bag = world.get::<Carrying>(dressed).expect("it was given no bag");
        assert_eq!(
            bag.count(|held| held.item.spell().is_some()),
            0,
            "a villager was handed a player's runes"
        );
        assert_eq!(
            world.get::<Wearing>(bare).unwrap().0.kit,
            Wardrobe::of(kit_worn(3)).kit
        );
    }

    fn heal(count: u16) -> Stack {
        Stack::new(Item::rune(Spell::Heal), count)
    }

    /// A body hurt, spent, poisoned and cut, after drinking the one `key` in
    /// its bag.
    fn downing(key: ItemKey) -> (App, Entity) {
        use mmorpg_net::dim2::{Afflicted, Condition};

        let mut app = App::new();
        app.add_observer(take_effect);
        let mut afflicted = Afflicted::default();
        afflicted.dose(Condition::Venom, 2, default());
        afflicted.dose(Condition::Bleed, 2, default());
        let mut health = Health::full(450);
        health.current = 100;
        let mut temper = crate::vitals::Temper::default();
        temper.since = 9.0;
        let who = app
            .world_mut()
            .spawn((
                health,
                Mana {
                    current: 0,
                    max: 500,
                },
                Rage::empty(1000),
                temper,
                afflicted,
                Carrying(holding(Stack::new(Item::Thing(key), 1))),
            ))
            .id();
        let drink = move |mut commands: Commands,
                          mut bodies: Query<(&mut Carrying, &mut Health)>| {
            let (mut bag, mut health) = bodies.get_mut(who).unwrap();
            assert!(sip(&mut commands, who, &mut bag.0, 0, &mut health, None));
        };
        app.world_mut().run_system_once(drink).unwrap();
        app.world_mut().flush();
        (app, who)
    }

    #[test]
    fn a_potion_mends_by_its_row_and_is_used_up() {
        use rareicon_world::items::item;

        let (app, who) = downing(item::POTION);
        let world = app.world();
        assert_eq!(
            u32::from(world.get::<Health>(who).unwrap().current),
            100 + restores(item::POTION).0 * SCALE
        );
        assert_eq!(world.get::<Carrying>(who).unwrap().used(), 0);
        assert!(world.get::<Sipped>(who).is_some(), "it waits nothing out");
        assert!(
            world.get::<mmorpg_net::dim2::Afflicted>(who).is_some(),
            "a potion cured what only an antidote does"
        );
    }

    #[test]
    fn an_antidote_takes_venom_and_a_bleed_off() {
        let (app, who) = downing(rareicon_world::items::item::ANTIDOTE);
        assert!(
            app.world()
                .get::<mmorpg_net::dim2::Afflicted>(who)
                .is_none()
        );
    }

    #[test]
    fn a_mana_potion_fills_mana_by_its_row() {
        use rareicon_world::items::item;

        let (app, who) = downing(item::MANA_POTION);
        assert_eq!(
            u32::from(app.world().get::<Mana>(who).unwrap().current),
            rouses(item::MANA_POTION).0 * SCALE
        );
    }

    #[test]
    fn a_rage_draught_fills_the_bar_and_keeps_it_from_cooling() {
        use rareicon_world::items::item;

        let (app, who) = downing(item::RAGE_DRAUGHT);
        assert_eq!(
            u32::from(app.world().get::<Rage>(who).unwrap().current),
            rouses(item::RAGE_DRAUGHT).1 * SCALE
        );
        assert_eq!(
            app.world().get::<crate::vitals::Temper>(who).unwrap().since,
            0.0
        );
    }

    #[test]
    fn an_iron_skin_potion_shields_as_the_blessing_does() {
        let (app, who) = downing(rareicon_world::items::item::IRON_SKIN_POTION);
        assert!(app.world().get::<crate::spells::Shielded>(who).is_some());
        assert!(app.world().get::<mmorpg_net::dim2::Blessed>(who).is_some());
    }

    /// The draught's edge goes on whoever drinks it, for its row's points.
    #[test]
    fn a_rage_draught_puts_an_edge_on() {
        use rareicon_world::items::item;
        let (app, who) = downing(item::RAGE_DRAUGHT);
        let (points, lasts) = sharpens(item::RAGE_DRAUGHT).expect("it sharpens");
        assert_eq!(
            app.world().get::<crate::combat::Sharpened>(who),
            Some(&crate::combat::Sharpened { points, lasts })
        );
    }

    /// What swallowing the one thing in a bag did: whether it went, and the
    /// health and energy that came back to a body nearly out of both.
    fn swallow(key: rareicon_world::items::ItemKey) -> (bool, u16, u16) {
        let mut world = World::new();
        let body = world.spawn_empty().id();
        let mut bag = Pack::<Stack>::default();
        assert!(bag.take_in(Stack::new(Item::Thing(key), 1)));
        let mut health = Health::full(60_000);
        health.current = 1;
        let mut energy = Energy::full(60_000);
        energy.current = 1;
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        let gone = sip(
            &mut commands,
            body,
            &mut bag,
            0,
            &mut health,
            Some(&mut energy),
        );
        assert_eq!(gone, bag.slots[0].is_none());
        (gone, health.current - 1, energy.current - 1)
    }

    /// Cooked food gives back what its row says, and more than it was raw;
    /// what only a still has a use for stays in the bag.
    #[test]
    fn a_cooked_meal_is_eaten_and_feeds_better_than_it_did_raw() {
        use rareicon_world::items::item;
        let (raw, cooked) = (swallow(item::MEAT), swallow(item::ROAST_MEAT));
        assert!(raw.0 && cooked.0);
        assert!(cooked.2 > raw.2 && cooked.1 > raw.1, "{raw:?} {cooked:?}");
        let (fish, grilled) = (swallow(item::SALMON), swallow(item::GRILLED_SALMON));
        assert!(grilled.1 > fish.1, "{fish:?} {grilled:?}");
        assert!(!swallow(item::HERB).0, "a herb eaten for nothing");
        assert!(!swallow(item::ROTTEN_MEAT).0, "rot eaten");
        assert!(!swallow(item::LOG).0, "a log eaten");
    }

    /// A flask is only asked for with something to break on: in reach of a
    /// creature it goes, and with nobody near it stays in the bag.
    #[test]
    fn a_flask_with_nothing_in_reach_is_kept() {
        use bevy::ecs::system::RunSystemOnce;
        use mmorpg_net::dim2::{Beast, Creature};
        use rareicon_world::items::{THROWN_REACH, item};
        let mut world = World::new();
        let slime = Vec2::new(4000.0, 4000.0);
        world.spawn((
            Beast::grown(Creature::Slime, 0, IVec2::ZERO, 0),
            Position(slime),
            Health::full(100),
        ));
        let mut bag = Pack::<Stack>::default();
        assert!(bag.take_in(Stack::new(Item::Thing(item::FIRE_FLASK), 1)));
        let wasted = |world: &mut World, from: Vec2, square: usize, bag: Pack<Stack>| {
            world
                .run_system_once(move |creatures: Query<crate::combat::Burnable>| {
                    thrown_at_nothing(&bag, square, from, &creatures)
                })
                .unwrap()
        };
        let near = slime - Vec2::X * (THROWN_REACH - 1.0);
        let far = slime - Vec2::X * (THROWN_REACH + 1.0);
        assert!(
            !wasted(&mut world, near, 0, bag.clone()),
            "refused in reach"
        );
        assert!(wasted(&mut world, far, 0, bag.clone()), "spent on the air");

        let mut potion = Pack::<Stack>::default();
        assert!(potion.take_in(Stack::new(Item::Thing(item::POTION), 1)));
        assert!(
            !wasted(&mut world, far, 0, potion),
            "a drink held to a flask's rule"
        );
    }

    fn owned(link: Entity) -> ControlledBy {
        ControlledBy {
            owner: link,
            lifetime: default(),
        }
    }

    fn player(world: &mut World, link: Entity, id: u64, at: Vec2, bag: Pack<Stack>) -> Entity {
        world
            .spawn((owned(link), PlayerId(id), Position(at), Carrying(bag)))
            .id()
    }

    fn companion(world: &mut World, link: Entity, owner: u64, at: Vec2) -> Entity {
        world
            .spawn((
                owned(link),
                Companion {
                    owner: PlayerId(owner),
                    slot: 1,
                },
                Position(at),
                Carrying::default(),
            ))
            .id()
    }

    fn holding(stack: Stack) -> Pack<Stack> {
        let mut bag = Pack::default();
        bag.take_in(stack);
        bag
    }

    fn full() -> Pack<Stack> {
        let mut bag = Pack::default();
        for _ in 0..BAG_SLOTS {
            bag.take_in(Stack::new(Item::Thing(DRINKS[0]), 1));
        }
        bag
    }

    fn runes(world: &World, who: Entity) -> u16 {
        world
            .get::<Carrying>(who)
            .unwrap()
            .count(|held| held.item == Item::rune(Spell::Heal))
    }

    const ME: TargetId = TargetId::Player(7);
    const MINE: TargetId = TargetId::Companion { owner: 7, slot: 1 };

    /// Two players side by side, seven offering eight from its own bag.
    fn market() -> (World, Entity, Entity, Entity, Entity) {
        let mut world = World::new();
        world.init_resource::<Ledger>();
        let seller = world.spawn_empty().id();
        let buyer = world.spawn_empty().id();
        let sells = player(&mut world, seller, 7, Vec2::ZERO, holding(heal(5)));
        let buys = player(&mut world, buyer, 8, Vec2::new(40.0, 0.0), Pack::default());
        (world, seller, buyer, sells, buys)
    }

    fn offering(world: &mut World, link: Entity, ask: TradeOffer) -> Result<Vec<Told>, Refused> {
        world
            .run_system_once(move |bags: Bags, mut ledger: ResMut<Ledger>| {
                offer(link, ask, &bags, &mut ledger)
            })
            .expect("the offer ran")
    }

    fn answering(world: &mut World, link: Entity, accept: bool) -> Result<(), Refused> {
        world
            .run_system_once(move |mut bags: Bags, mut ledger: ResMut<Ledger>| {
                answer(
                    link,
                    TradeAnswer { from: 7, accept },
                    &mut bags,
                    &mut ledger,
                )
            })
            .expect("the answer ran")
    }

    fn three_heals() -> TradeOffer {
        TradeOffer {
            body: ME,
            to: 8,
            square: 0,
            count: 3,
        }
    }

    #[test]
    fn an_offer_moves_nothing_until_it_is_taken() {
        let (mut world, seller, buyer, sells, buys) = market();
        let told = offering(&mut world, seller, three_heals()).unwrap();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].0, buyer, "the offer went to somebody else");
        assert_eq!(told[0].1.stack, Some(heal(3)));
        assert_eq!(runes(&world, sells), 5);

        assert_eq!(answering(&mut world, buyer, true), Ok(()));
        assert_eq!(runes(&world, sells), 2);
        assert_eq!(runes(&world, buys), 3);
    }

    #[test]
    fn a_refused_offer_moves_nothing() {
        let (mut world, seller, buyer, sells, buys) = market();
        offering(&mut world, seller, three_heals()).unwrap();
        assert_eq!(answering(&mut world, buyer, false), Ok(()));
        assert_eq!(answering(&mut world, buyer, true), Err(Refused::NoOffer));
        assert_eq!((runes(&world, sells), runes(&world, buys)), (5, 0));
    }

    #[test]
    fn taking_twice_takes_once() {
        let (mut world, seller, buyer, sells, buys) = market();
        offering(&mut world, seller, three_heals()).unwrap();
        assert_eq!(answering(&mut world, buyer, true), Ok(()));
        assert_eq!(answering(&mut world, buyer, true), Err(Refused::NoOffer));
        assert_eq!((runes(&world, sells), runes(&world, buys)), (2, 3));
    }

    #[test]
    fn only_the_player_offered_can_take_it() {
        let (mut world, seller, _, sells, _) = market();
        let thief = world.spawn_empty().id();
        let steals = player(&mut world, thief, 9, Vec2::ZERO, Pack::default());
        offering(&mut world, seller, three_heals()).unwrap();
        assert_eq!(answering(&mut world, thief, true), Err(Refused::NoOffer));
        assert_eq!(answering(&mut world, seller, true), Err(Refused::NoOffer));
        assert_eq!((runes(&world, sells), runes(&world, steals)), (5, 0));
    }

    #[test]
    fn an_offer_of_somebody_elses_bag_is_refused() {
        let (mut world, _, buyer, sells, _) = market();
        assert_eq!(
            offering(&mut world, buyer, three_heals()),
            Err(Refused::NotYours)
        );
        let to_myself = TradeOffer {
            to: 7,
            ..three_heals()
        };
        let seller = world.get::<ControlledBy>(sells).unwrap().owner;
        assert_eq!(
            offering(&mut world, seller, to_myself),
            Err(Refused::Yourself)
        );
        let too_many = TradeOffer {
            count: 6,
            ..three_heals()
        };
        assert_eq!(
            offering(&mut world, seller, too_many),
            Err(Refused::NotThere)
        );
        assert!(world.resource::<Ledger>().0.is_empty());
    }

    #[test]
    fn an_offer_out_of_reach_is_refused_and_one_walked_away_from_lapses() {
        let (mut world, seller, buyer, sells, buys) = market();
        world.get_mut::<Position>(buys).unwrap().0 = Vec2::new(HAND_REACH + 1.0, 0.0);
        assert_eq!(
            offering(&mut world, seller, three_heals()),
            Err(Refused::OutOfReach)
        );

        world.get_mut::<Position>(buys).unwrap().0 = Vec2::ZERO;
        offering(&mut world, seller, three_heals()).unwrap();
        world.get_mut::<Position>(sells).unwrap().0 = Vec2::new(0.0, HAND_REACH + 1.0);
        let gone = world
            .run_system_once(|bags: Bags, mut ledger: ResMut<Ledger>| {
                lapse(0.1, &bags, &mut ledger)
            })
            .unwrap();
        assert_eq!(
            gone,
            vec![(
                buyer,
                Offered {
                    from: 7,
                    stack: None
                }
            )]
        );
        assert_eq!(answering(&mut world, buyer, true), Err(Refused::NoOffer));
        assert_eq!((runes(&world, sells), runes(&world, buys)), (5, 0));
    }

    #[test]
    fn an_offer_lapses_in_time_and_when_its_offerer_leaves() {
        let (mut world, seller, _, sells, _) = market();
        offering(&mut world, seller, three_heals()).unwrap();
        let lapsing = |world: &mut World, step: f32| {
            world
                .run_system_once(move |bags: Bags, mut ledger: ResMut<Ledger>| {
                    lapse(step, &bags, &mut ledger)
                })
                .unwrap()
        };
        assert!(lapsing(&mut world, OFFER_LASTS - 1.0).is_empty());
        assert_eq!(lapsing(&mut world, 2.0).len(), 1);

        offering(&mut world, seller, three_heals()).unwrap();
        world.despawn(sells);
        assert_eq!(
            lapsing(&mut world, 0.1).len(),
            1,
            "a gone offerer's offer stood"
        );
        assert!(world.resource::<Ledger>().0.is_empty());
    }

    #[test]
    fn taking_an_offer_whose_things_were_spent_moves_nothing() {
        let (mut world, seller, buyer, sells, buys) = market();
        offering(&mut world, seller, three_heals()).unwrap();
        world.get_mut::<Carrying>(sells).unwrap().slots[0] = Some(heal(2));
        assert_eq!(answering(&mut world, buyer, true), Err(Refused::NotThere));
        assert_eq!((runes(&world, sells), runes(&world, buys)), (2, 0));
    }

    #[test]
    fn taking_an_offer_with_no_room_loses_nothing() {
        let (mut world, seller, buyer, sells, buys) = market();
        world.get_mut::<Carrying>(buys).unwrap().0 = full();
        offering(&mut world, seller, three_heals()).unwrap();
        assert_eq!(answering(&mut world, buyer, true), Err(Refused::NoRoom));
        assert_eq!(runes(&world, sells), 5);
        assert_eq!(world.get::<Carrying>(buys).unwrap().used(), BAG_SLOTS);
    }

    #[test]
    fn a_companion_can_be_what_offers() {
        let (mut world, seller, buyer, _, buys) = market();
        let friend = companion(&mut world, seller, 7, Vec2::new(20.0, 0.0));
        world.get_mut::<Carrying>(friend).unwrap().0 = holding(heal(4));
        let from_friend = TradeOffer {
            body: MINE,
            ..three_heals()
        };
        offering(&mut world, seller, from_friend).unwrap();
        assert_eq!(answering(&mut world, buyer, true), Ok(()));
        assert_eq!((runes(&world, friend), runes(&world, buys)), (1, 3));
    }

    #[test]
    fn a_new_offer_to_somebody_else_withdraws_the_last() {
        let (mut world, seller, buyer, ..) = market();
        let other = world.spawn_empty().id();
        player(&mut world, other, 9, Vec2::ZERO, Pack::default());
        offering(&mut world, seller, three_heals()).unwrap();
        let told = offering(
            &mut world,
            seller,
            TradeOffer {
                to: 9,
                ..three_heals()
            },
        )
        .unwrap();
        assert!(told.contains(&(
            buyer,
            Offered {
                from: 7,
                stack: None
            }
        )));
        assert_eq!(answering(&mut world, buyer, true), Err(Refused::NoOffer));
    }

    #[test]
    fn a_body_nothing_has_dressed_holds_the_kits_tools() {
        let held = hands(None);
        assert!(held.axe && held.pickaxe && held.sword && !held.hoe);
    }

    #[test]
    fn a_hoe_put_on_takes_the_pickaxes_hand() {
        let mut wardrobe = Wardrobe::of(kit_worn(0));
        let off = wardrobe.wear(rareicon_world::items::Garb::new(Slot::Pick, HOE, WOODEN));
        assert!(off.is_some_and(|garb| garb.slot == Slot::Pick));
        let held = Held::of(&wardrobe);
        assert!(held.hoe && !held.pickaxe);
    }

    #[test]
    fn a_character_starts_with_runes_and_a_companion_without() {
        let rune = |bag: &Pack<Stack>| bag.count(|held| held.item.spell().is_some());
        assert!(rune(&kit_bag()) > 0);
        assert_eq!(rune(&kit_companion()), 0);
    }
}
