//! Casting: what a spell costs and what pressing its key does. Effects live
//! elsewhere (`Bless` in `actor::blessing`, `Hurt` in `vitals`). Every cast
//! spends a rune from the caster's bag; cooldowns are per spell, not per key.

use std::sync::OnceLock;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_spells::SpellDb;

use crate::GameSet;
use crate::actor::blessing::{Bless, SHIELD_HEALTH};
use crate::actor::memao::Facing;
use crate::actor::player::Velocity;
use crate::actor::solid::Solids;
use crate::actor::vitals::{Dead, Mana};
use crate::i18n::keys::hotbar::why;
use crate::input::Pointing;
use crate::ui::inventory::Bag;
use crate::world::chunk::TILE_SIZE;

/// Costs come from `docs/spelldb` via [`spellbook`], keyed by [`Spell::slug`];
/// the tests hold variants and rows to each other.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Spell {
    HolyShield,
    VenomBolt,
    /// What it raises depends on the ground underfoot; see `actor::minion`.
    SummonMinion,
    Heal,
    /// Loosed from a wand in the sword's hand by the slash key; never on the bar.
    IceShard,
}

/// In hotbar order.
pub const SPELLS: [Spell; 4] = [
    Spell::HolyShield,
    Spell::VenomBolt,
    Spell::SummonMinion,
    Spell::Heal,
];

/// Every spell cast from a wand rather than read off a rune.
pub const WIELDED: [Spell; 1] = [Spell::IceShard];

/// Decoded lazily rather than in `Startup` because tests and tooltips read
/// costs without an `App`.
fn spellbook() -> &'static SpellDb {
    static BOOK: OnceLock<SpellDb> = OnceLock::new();
    BOOK.get_or_init(|| {
        SpellDb::from_bytes(kbve_registry::SPELLDB).expect("the baked spell registry decodes")
    })
}

impl Spell {
    /// Every number below comes from here so the server rules by the same row.
    pub fn rules(self) -> rareicon_world::spells::Spell {
        use rareicon_world::spells::Spell as Rules;
        match self {
            Spell::HolyShield => Rules::HolyShield,
            Spell::VenomBolt => Rules::VenomBolt,
            Spell::SummonMinion => Rules::SummonMinion,
            Spell::Heal => Rules::Heal,
            Spell::IceShard => Rules::IceShard,
        }
    }

    pub fn name(self) -> &'static str {
        spellbook().display_name(bevy_spells::ProtoSpellId::from_ref(self.slug()))
    }

    pub fn rune_name(self) -> &'static str {
        rareicon_world::items::get(self.rune_key()).name.as_str()
    }

    /// The key into `docs/spelldb`.
    pub fn slug(self) -> &'static str {
        self.rules().slug()
    }

    /// Not derived from the spell's name: runes and scrolls are separate
    /// `docs/itemdb` rows.
    pub fn rune_key(self) -> rareicon_world::items::ItemKey {
        rareicon_world::items::rune(self.rules())
    }

    /// A row with no `mana_cost` casts for free.
    pub fn mana(self) -> u32 {
        self.rules().mana()
    }

    /// [`Self::mana`] in the units a pool counts in.
    pub fn draws(self) -> u32 {
        self.rules().draws()
    }

    /// Real seconds. Short on purpose: the rune limits spamming, this only stops
    /// a double-press.
    pub fn cooldown(self) -> f32 {
        self.rules().cooldown()
    }

    /// Meaning is per spell: Holy Shield's armour, Venom Bolt's venom strength.
    pub fn power(self) -> i32 {
        self.rules().power()
    }

    /// Game minutes, so the duration scales with day length; see [`Self::seconds`].
    pub fn minutes(self) -> f32 {
        self.rules().minutes()
    }

    /// [`Self::minutes`] in real seconds at the current day length.
    pub fn seconds(self) -> f32 {
        self.rules().seconds()
    }

    /// Thrown spells are aimed along a line (see `actor::bolt`) and can miss.
    pub fn flies(self) -> bool {
        self.rules().flies()
    }

    /// Hardcoded because the schema has no field for it.
    pub fn form(self) -> Form {
        match self {
            // Every rune in `docs/itemdb` is a tome.
            Spell::HolyShield | Spell::VenomBolt | Spell::SummonMinion | Spell::Heal => Form::Book,
            // Never read; a wand is not a rune.
            Spell::IceShard => Form::Book,
        }
    }

    /// Includes the caster: `ally` means any friendly body, while `self` means
    /// only the caster.
    pub fn lands_on_a_friend(self) -> bool {
        self.rules().lands_on_a_friend()
    }

    /// Read off the row's `effect` so a new summon needs only a row.
    pub fn summons(self) -> bool {
        self.rules().summons()
    }

    /// True for every spell; hardcoded because the schema has no field. A spell
    /// meant to be cast on the move should get one in `docs/spelldb`.
    pub fn holds_still(self) -> bool {
        true
    }

    /// World units; the row states tiles.
    pub fn reach(self) -> f32 {
        self.rules().reach()
    }

    /// Hit radius in world units; the row states tiles.
    pub fn girth(self) -> f32 {
        self.rules().girth()
    }

    /// Real seconds, not world minutes: a cast takes as long whatever the sky is
    /// doing. For a thrown spell this is also aiming time.
    pub fn gathering(self) -> f32 {
        self.rules().gathering()
    }

    /// Hotbar tooltip, built from the same row and constants the spell uses.
    pub fn told(self) -> String {
        match self {
            Spell::HolyShield => format!(
                "+{SHIELD_HEALTH} health, +{} armour and a ward against weak \
                 venom, for {:.0} minutes. On yourself or on a friend within \
                 {} tiles; it armours somebody on the ground without getting \
                 them up.",
                self.power(),
                self.minutes(),
                self.rules().range_tiles()
            ),
            Spell::VenomBolt => format!(
                "Gathers for {:.0}s, then flies where it is pointed. Poisons \
                 the first thing it touches for {} a tick, up to {} tiles.",
                self.gathering(),
                self.power(),
                self.rules().range_tiles()
            ),
            Spell::SummonMinion => format!(
                "Raises a minion out of whatever is underfoot. It hits for \
                 {} and stays {:.0} hours, or for good once it has been near you \
                 for {:.0}s.",
                self.power(),
                self.minutes() / 60.0,
                rareicon_world::spells::MINION_GROWS
            ),
            Spell::Heal => format!(
                "Mends {} health at once, on yourself or on a friend within \
                 {} tiles. A friend on the ground is mended back onto their \
                 feet; you cannot do that for yourself.",
                self.power(),
                self.rules().range_tiles()
            ),
            Spell::IceShard => format!(
                "Loosed from the wand the moment it is asked for, for {} mana. \
                 Breaks on the first thing it meets for {}, up to {} tiles.",
                self.mana(),
                self.power(),
                self.rules().range_tiles()
            ),
        }
    }

    /// Cast from a wand in hand rather than read off a rune.
    pub fn wielded(self) -> bool {
        self.rules().wielded()
    }

    /// World units a second it flies at.
    pub fn speed(self) -> f32 {
        self.rules().speed()
    }
}

/// Per-caster cooldowns, keyed by spell.
#[derive(Component, Debug, Default)]
pub struct Cooling(HashMap<Spell, Timer>);

impl Cooling {
    pub fn ready(&self, spell: Spell) -> bool {
        self.0.get(&spell).is_none_or(Timer::is_finished)
    }

    /// Seconds left and fraction elapsed, for a hotbar sweep.
    pub fn left(&self, spell: Spell) -> Option<(f32, f32)> {
        let timer = self.0.get(&spell).filter(|timer| !timer.is_finished())?;
        Some((timer.remaining_secs(), timer.fraction()))
    }

    /// For a cast the server refused, which never began.
    #[cfg(feature = "net")]
    pub fn clear(&mut self, spell: Spell) {
        self.0.remove(&spell);
    }

    fn start(&mut self, spell: Spell) {
        self.0.insert(
            spell,
            Timer::from_seconds(spell.cooldown(), TimerMode::Once),
        );
    }
}

/// A request to cast; [`cast`] alone decides whether it happens.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Cast {
    pub who: Entity,
    pub spell: Spell,
    /// The target when it is not the caster. The asker chooses; [`cast`] refuses
    /// a bad one.
    pub at: Option<Entity>,
}

impl Cast {
    /// A spell laid on the caster.
    pub fn on(who: Entity, spell: Spell) -> Cast {
        Cast {
            who,
            spell,
            at: None,
        }
    }

    pub fn target(self) -> Entity {
        self.at.unwrap_or(self.who)
    }

    pub fn laid_on_another(self) -> bool {
        self.target() != self.who
    }
}

/// Kept apart from [`Spell`] so the naming is the game's and the sheet number
/// the pack's; see [`Form::sheet`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(
    dead_code,
    reason = "the forms a spell can take; nothing is a tablet or a scroll yet"
)]
pub enum Form {
    Book,
    Tablet,
    Scroll,
}

impl Form {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn name(self) -> &'static str {
        match self {
            Form::Book => "tome",
            Form::Tablet => "tablet",
            Form::Scroll => "scroll",
        }
    }

    /// Sheet of the pack's `Read` layer. Only `read_001`, a book, ships; the
    /// other forms fall back to it until a sheet is baked for them.
    pub fn sheet(self) -> u16 {
        match self {
            Form::Book => 1,
            Form::Tablet | Form::Scroll => 1,
        }
    }
}

/// Carried on [`Fizzled`] rather than logged, so the interface can tell the player.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fizzle {
    NoRune,
    NoMana,
    TooSoon,
    /// Already gathering a spell.
    Busy,
    /// Nowhere to put a summon.
    NoRoom,
    /// Out of reach, not on our side, or gone: one refusal, since the screen
    /// already shows which.
    NoTarget,
    /// A wand's spell, with no wand in hand.
    NoWand,
    /// Online, the party has all the minions it may.
    Standing,
}

/// Tiles a summoning needs clear below the caster: room for the ritual and for
/// the minion, which arrives there and would otherwise spawn inside something.
/// Below, because everything is drawn facing the player.
pub const ROOM: i32 = 3;

/// Whether there is [`ROOM`] clear of anything solid below a caster.
///
/// Sampled at tile centres rather than swept as a box; cheap and exact enough.
fn has_room(feet: Vec2, solids: &Solids) -> bool {
    let step = TILE_SIZE as f32;
    (1..=ROOM).all(|tile| {
        let spot = feet - Vec2::Y * (tile as f32 * step);
        // Grown by half a tile so each sample covers a tile.
        !solids.taken(spot, step / 2.0)
    })
}

impl Fizzle {
    /// What the player is told, by its key in the catalog.
    pub fn key(self) -> &'static str {
        match self {
            Fizzle::NoRune => why::NO_RUNE,
            Fizzle::NoMana => why::NO_MANA,
            Fizzle::TooSoon => why::TOO_SOON,
            Fizzle::Busy => why::BUSY,
            Fizzle::NoRoom => why::NO_ROOM,
            Fizzle::NoTarget => why::NO_TARGET,
            Fizzle::NoWand => why::NO_WAND,
            Fizzle::Standing => why::STANDING,
        }
    }
}

/// Whether the player's party has all the minions it may, as far as this screen
/// sees: `net::minions` keeps it, and alone there is none and no limit.
#[derive(Resource, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "net"),
    allow(dead_code, reason = "only a server limits")
)]
pub struct MinionsFull(pub bool);

/// Raised when a cast was asked for and refused.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Fizzled {
    pub who: Entity,
    pub spell: Spell,
    pub why: Fizzle,
}

/// A spell being gathered. Everything is paid when this is inserted, so an
/// interrupted cast is wasted, not refunded. The aim is read on release; the
/// target is fixed at the start so a heal does not drift to whoever is nearest
/// the cursor.
#[derive(Component, Debug)]
pub struct Gathering {
    pub spell: Spell,
    at: Option<Entity>,
    left: Timer,
    /// Another body's, drawn off the server's word: what it does is laid
    /// there, and aimed at this client's cursor here it would be wrong.
    watched: bool,
}

/// A summoning whose answer from the server is still out. Apart from
/// [`Gathering`], as a cast broken off is answered all the same.
#[cfg(feature = "net")]
#[derive(Component, Debug)]
pub struct Unanswered {
    pub spell: Spell,
    /// Runes of it left in the bag once it was paid for.
    pub kept: u16,
    /// Seconds since it was asked for.
    pub waited: f32,
    /// Whether the server was seen to begin it.
    pub begun: bool,
}

impl Gathering {
    /// From 0 to 1; drawn by `ui::hotbar::show_cast`.
    pub fn fraction(&self) -> f32 {
        self.left.fraction()
    }

    /// A cast this client did not begin: `net::spells` builds one from what
    /// the server says another body is casting, so the rig reads the rune for
    /// it exactly as it does for our own.
    #[cfg(any(test, feature = "net"))]
    pub fn of(spell: Spell, seconds: f32) -> Self {
        Self {
            spell,
            at: None,
            left: Timer::from_seconds(seconds, TimerMode::Once),
            watched: true,
        }
    }
}

/// A paid-for cast broken off. Unlike [`Fizzled`] the rune and cooldown are
/// spent, so the player is told.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Interrupted {
    pub who: Entity,
    pub spell: Spell,
}

/// A spell actually cast, as opposed to [`Cast`], so the gesture does not play
/// on a refused cast. `toward` is the facing, or zero for a self-cast; carried
/// here so the rig need not know what a target is.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Woven {
    pub who: Entity,
    pub spell: Spell,
    pub toward: Vec2,
}

pub struct SpellPlugin;

impl Plugin for SpellPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Cast>()
            .add_message::<Fizzled>()
            .add_message::<Interrupted>()
            .add_message::<Woven>()
            .add_systems(
                Update,
                // `let_go` after `cast` so an instant spell is not let go twice;
                // `break_off` before `let_go` so moving this frame loses the spell.
                (cool, cast, break_off, let_go)
                    .chain()
                    // Before what answers a cast, so it lands this frame. Only
                    // direct message readers need listing; `bolt` and `minion`
                    // read their own markers.
                    .before(crate::actor::vitals::mended)
                    .in_set(GameSet::Simulate),
            );
    }
}

fn cool(time: Res<Time>, mut casters: Query<&mut Cooling>) {
    for mut cooling in &mut casters {
        for timer in cooling.0.values_mut() {
            timer.tick(time.delta());
        }
    }
}

/// Every message a cast can turn into, bundled to keep system signatures short.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Outcomes<'w> {
    blessings: MessageWriter<'w, Bless>,
    mended: MessageWriter<'w, crate::actor::vitals::Mended>,
    fizzles: MessageWriter<'w, Fizzled>,
    woven: MessageWriter<'w, Woven>,
}

impl Outcomes<'_> {
    fn refuse(&mut self, who: Entity, spell: Spell, why: Fizzle) {
        self.fizzles.write(Fizzled { who, spell, why });
    }
}

/// Checks cheapest-to-undo first and spends nothing until everything is
/// affordable, so a fizzled cast costs nothing. Instant spells are [`Woven`]
/// here; others become a [`Gathering`], already paid for.
fn cast(
    mut commands: Commands,
    mut asked: MessageReader<Cast>,
    mut out: Outcomes,
    // The caster's own bag; no bag is the same refusal as no runes.
    mut bags: Query<&mut Bag>,
    mut casters: Query<(
        Option<&mut Mana>,
        Option<&mut Cooling>,
        Option<&Dead>,
        Option<&crate::actor::downed::Downed>,
        Option<&Gathering>,
        Option<&Transform>,
        Option<&Facing>,
        Option<&crate::actor::attire::Worn>,
    )>,
    pointing: Res<Pointing>,
    solids: Res<Solids>,
    full: Option<Res<MinionsFull>>,
    // `Ours` rather than `PartyMember`: a minion is on our side without being
    // in the line.
    friends: crate::actor::party::Standing,
) {
    // `Gathering` goes in through `Commands`, so one begun this frame is not on the body yet.
    let mut begun: Vec<Entity> = Vec::new();
    for ask in asked.read() {
        let Ok((mana, cooling, dead, down, gathering, at, facing, worn)) = casters.get_mut(ask.who)
        else {
            continue;
        };
        if dead.is_some() {
            continue;
        }
        // Silently, like death: a downed body has no hands free, and a self-heal
        // would let it get itself up. See `actor::downed`.
        if down.is_some() {
            continue;
        }

        // Before the cooldown, since the two overlap and "already casting" is
        // the truer answer.
        let gathers = ask.spell.gathering() > 0.0;
        if gathering.is_some() || (gathers && begun.contains(&ask.who)) {
            out.refuse(ask.who, ask.spell, Fizzle::Busy);
            continue;
        }
        if ask.spell.summons() && full.as_ref().is_some_and(|full| full.0) {
            out.refuse(ask.who, ask.spell, Fizzle::Standing);
            continue;
        }
        if cooling.as_ref().is_some_and(|c| !c.ready(ask.spell)) {
            out.refuse(ask.who, ask.spell, Fizzle::TooSoon);
            continue;
        }
        let cost = ask.spell.draws();
        if mana.as_ref().is_some_and(|mana| mana.now() < cost) {
            out.refuse(ask.who, ask.spell, Fizzle::NoMana);
            continue;
        }
        // One refusal for wrong spell kind, gone friend, or out of range.
        if ask.laid_on_another() {
            let here = at.map(|at| at.translation.truncate());
            let there = friends
                .get(ask.target())
                .ok()
                .map(|(_, at)| at.translation.truncate());
            let near = match (here, there) {
                (Some(here), Some(there)) => here.distance(there) <= ask.spell.reach(),
                _ => false,
            };
            if !ask.spell.lands_on_a_friend() || !near {
                out.refuse(ask.who, ask.spell, Fizzle::NoTarget);
                continue;
            }
        }

        // Last refusal before spending, since it is the only one a step fixes.
        if ask.spell.summons() && at.is_some_and(|at| !has_room(at.translation.truncate(), &solids))
        {
            out.refuse(ask.who, ask.spell, Fizzle::NoRoom);
            continue;
        }
        if ask.spell.wielded() {
            let in_hand = worn
                .and_then(|worn| worn.get(crate::actor::attire::Slot::Sword))
                .and_then(|held| rareicon_world::items::Garb::from(held).casts());
            if in_hand != Some(ask.spell.rules()) {
                out.refuse(ask.who, ask.spell, Fizzle::NoWand);
                continue;
            }
        } else if !bags
            .get_mut(ask.who)
            .is_ok_and(|mut bag| bag.spend(ask.spell))
        {
            out.refuse(ask.who, ask.spell, Fizzle::NoRune);
            continue;
        }

        if let Some(mut mana) = mana {
            mana.take(cost);
        }
        match cooling {
            Some(mut cooling) => cooling.start(ask.spell),
            None => {
                let mut fresh = Cooling::default();
                fresh.start(ask.spell);
                commands.entity(ask.who).insert(fresh);
            }
        }

        if gathers {
            commands.entity(ask.who).insert(Gathering {
                spell: ask.spell,
                at: ask.at,
                left: Timer::from_seconds(ask.spell.gathering(), TimerMode::Once),
                watched: false,
            });
            begun.push(ask.who);
            #[cfg(feature = "net")]
            if ask.spell.summons() {
                commands.entity(ask.who).insert(Unanswered {
                    spell: ask.spell,
                    kept: bags.get(ask.who).map_or(0, |bag| bag.runes(ask.spell)),
                    waited: 0.0,
                    begun: false,
                });
            }
            continue;
        }
        let toward = match (ask.spell.flies(), at) {
            (true, Some(at)) => aimed(&pointing, at.translation.truncate(), facing),
            _ => Vec2::ZERO,
        };
        loose(&mut out, *ask, toward);
    }
}

/// Where a thrown spell goes from `from`: at the cursor, or with no cursor on
/// the world -- over a panel, outside the window, or a phone with no finger
/// down -- where the caster faces, rather than a paid-for cast eaten.
fn aimed(pointing: &Pointing, from: Vec2, facing: Option<&Facing>) -> Vec2 {
    pointing
        .0
        .map(|aim| (aim - from).normalize_or_zero())
        .filter(|toward| *toward != Vec2::ZERO)
        .unwrap_or_else(|| facing.map_or(Vec2::X, |facing| facing.heading()))
}

/// Keyed on [`Velocity`] rather than the transform, which also moves when the
/// caster is nudged by something else.
fn break_off(
    mut commands: Commands,
    mut broken: MessageWriter<Interrupted>,
    casting: Query<(Entity, &Gathering, &Velocity)>,
) {
    for (who, gathering, velocity) in &casting {
        if !gathering.spell.holds_still() || velocity.0 == Vec2::ZERO {
            continue;
        }
        commands.entity(who).remove::<Gathering>();
        broken.write(Interrupted {
            who,
            spell: gathering.spell,
        });
    }
}

/// The aim is read only now, at release. A caster who died mid-cast has lost the rune.
pub(crate) fn let_go(
    mut commands: Commands,
    time: Res<Time>,
    pointing: Res<Pointing>,
    mut out: Outcomes,
    mut casters: Query<(
        Entity,
        &mut Gathering,
        &Transform,
        Option<&Dead>,
        Option<&Facing>,
    )>,
) {
    for (who, mut gathering, at, dead, facing) in &mut casters {
        if dead.is_some() {
            commands.entity(who).remove::<Gathering>();
            continue;
        }
        if !gathering.left.tick(time.delta()).is_finished() {
            continue;
        }
        let held = Cast {
            who,
            spell: gathering.spell,
            at: gathering.at,
        };
        commands.entity(who).remove::<Gathering>();
        if gathering.watched {
            out.woven.write(Woven {
                who,
                spell: gathering.spell,
                toward: Vec2::ZERO,
            });
            continue;
        }

        let toward = aimed(&pointing, at.translation.truncate(), facing);
        loose(&mut out, held, toward);
    }
}

/// Announces the cast and applies its non-projectile effects; `actor::bolt`
/// and `actor::minion` answer [`Woven`] themselves.
fn loose(out: &mut Outcomes, ask: Cast, toward: Vec2) {
    let (who, spell) = (ask.who, ask.spell);
    out.woven.write(Woven { who, spell, toward });
    match spell {
        Spell::HolyShield => {
            out.blessings.write(Bless {
                target: ask.target(),
            });
        }
        // Answered by `actor::bolt`, and the shard by `actor::shard`.
        Spell::VenomBolt | Spell::IceShard => {}
        // Answered by `actor::minion`.
        Spell::SummonMinion => {}
        // The row states points and a pool counts in tenths.
        Spell::Heal => {
            out.mended.write(crate::actor::vitals::Mended {
                who: ask.target(),
                by: who,
                amount: spell.power().max(0) as u32 * crate::actor::stats::SCALE,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::solid::Blocking;
    use crate::ui::inventory::Stack;

    /// Two runes of everything, full mana, and a cursor to the east.
    fn ready() -> (App, Entity) {
        let mut bag = Bag::default();
        for spell in SPELLS {
            bag.take_in(Stack::Rune { spell, count: 2 });
        }

        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<Solids>();
        app.insert_resource(Pointing(Some(Vec2::new(100.0, 0.0))));
        app.add_message::<Cast>()
            .add_message::<Bless>()
            .add_message::<crate::actor::vitals::Mended>()
            .add_message::<Fizzled>()
            .add_message::<Woven>()
            .add_systems(Update, (cast, let_go).chain());

        let who = app
            .world_mut()
            .spawn((
                Mana::new(100 * crate::actor::stats::SCALE),
                Transform::default(),
                bag,
            ))
            .id();
        (app, who)
    }

    /// Collected per frame: a message lives two frames and a cast lasts dozens.
    fn wait(app: &mut App, seconds: f32) -> Vec<Woven> {
        let step = std::time::Duration::from_millis(50);
        // One cursor across the wait, or a message is read twice.
        let mut cursor = app.world().resource::<Messages<Woven>>().get_cursor();
        let mut heard = Vec::new();
        for _ in 0..((seconds / 0.05).ceil() as u32 + 2) {
            app.world_mut().resource_mut::<Time>().advance_by(step);
            app.update();
            let messages = app.world().resource::<Messages<Woven>>();
            heard.extend(cursor.read(messages).copied());
        }
        heard
    }

    fn held(app: &App, who: Entity, spell: Spell) -> u16 {
        app.world()
            .entity(who)
            .get::<Bag>()
            .map_or(0, |bag| bag.runes(spell))
    }

    fn refusal(app: &App) -> Option<Fizzle> {
        let messages = app.world().resource::<Messages<Fizzled>>();
        let mut reader = messages.get_cursor();
        reader.read(messages).map(|fizzled| fizzled.why).next()
    }

    #[test]
    fn a_summoning_needs_the_ground_in_front_of_it_clear() {
        let step = TILE_SIZE as f32;
        let rock = Blocking {
            half: Vec2::splat(step / 2.0),
        };
        let here = Vec2::ZERO;

        assert!(
            has_room(here, &Solids::default()),
            "empty ground is not room enough"
        );
        assert!(
            !has_room(here, &Solids::of([(here - Vec2::Y * step * 2.0, rock)])),
            "a boulder two tiles below is stood in the ritual"
        );
        assert!(
            has_room(
                here,
                &Solids::of([(here - Vec2::Y * step * (ROOM + 2) as f32, rock)])
            ),
            "a boulder well past the ritual refuses the cast"
        );
        assert!(
            has_room(here, &Solids::of([(here + Vec2::Y * step * 2.0, rock)])),
            "a boulder behind the caster refuses the cast"
        );
        assert!(
            has_room(here, &Solids::of([(here + Vec2::X * step * 3.0, rock)])),
            "a boulder beside the caster refuses the cast"
        );
    }

    fn castings(app: &App) -> Vec<Woven> {
        let messages = app.world().resource::<Messages<Woven>>();
        let mut reader = messages.get_cursor();
        reader.read(messages).copied().collect()
    }

    fn wand() -> crate::actor::attire::Worn {
        use crate::actor::attire::{Garb, Slot, Worn};
        let mut worn = Worn::default();
        worn.wear(Garb::new(Slot::Sword, rareicon_world::items::WAND, 0));
        worn
    }

    #[test]
    fn a_shard_leaves_the_wand_at_once_for_mana_alone() {
        let (mut app, who) = ready();
        app.world_mut().entity_mut(who).insert(wand());
        let runes: Vec<u16> = SPELLS.map(|spell| held(&app, who, spell)).to_vec();
        app.world_mut()
            .write_message(Cast::on(who, Spell::IceShard));
        app.update();

        let said = castings(&app);
        assert_eq!(said.len(), 1, "the shard was not loosed at once");
        assert_eq!(said[0].spell, Spell::IceShard);
        assert!(
            said[0].toward.x > 0.99,
            "it went {} not at the cursor",
            said[0].toward
        );
        assert_eq!(
            app.world().get::<Mana>(who).unwrap().now(),
            100 * crate::actor::stats::SCALE - Spell::IceShard.draws()
        );
        assert_eq!(Spell::IceShard.mana(), 5);
        assert_eq!(
            SPELLS.map(|spell| held(&app, who, spell)).to_vec(),
            runes,
            "a wand spent a rune"
        );
    }

    #[test]
    fn a_shard_with_no_wand_in_hand_is_refused() {
        let (mut app, who) = ready();
        app.world_mut()
            .write_message(Cast::on(who, Spell::IceShard));
        app.update();
        assert_eq!(refusal(&app), Some(Fizzle::NoWand));
        assert!(castings(&app).is_empty());
    }

    #[test]
    fn a_shard_short_of_its_mana_is_refused_as_any_spell_is() {
        let (mut app, _) = ready();
        let poor = app
            .world_mut()
            .spawn((
                Mana::new(Spell::IceShard.draws() - 1),
                Transform::default(),
                wand(),
            ))
            .id();
        app.world_mut()
            .write_message(Cast::on(poor, Spell::IceShard));
        app.update();
        assert_eq!(refusal(&app), Some(Fizzle::NoMana));
        assert!(castings(&app).is_empty());
    }

    #[test]
    fn a_fizzled_cast_costs_nothing() {
        let (mut app, _) = ready();
        // Its own bag: without one it would be refused for want of a rune and
        // pass for the wrong reason.
        let mut bag = Bag::default();
        bag.take_in(Stack::Rune {
            spell: Spell::HolyShield,
            count: 2,
        });
        let poor = app
            .world_mut()
            .spawn((Mana::new(1), Transform::default(), bag))
            .id();
        app.world_mut()
            .write_message(Cast::on(poor, Spell::HolyShield));
        app.update();

        assert_eq!(refusal(&app), Some(Fizzle::NoMana));
        assert_eq!(
            held(&app, poor, Spell::HolyShield),
            2,
            "a cast that failed took a rune anyway"
        );
    }

    #[test]
    fn a_blessing_happens_the_moment_it_is_asked_for() {
        let (mut app, who) = ready();
        app.world_mut()
            .write_message(Cast::on(who, Spell::HolyShield));
        app.update();

        assert_eq!(held(&app, who, Spell::HolyShield), 1);
        assert_eq!(
            app.world().entity(who).get::<Mana>().unwrap().now(),
            100 * crate::actor::stats::SCALE - Spell::HolyShield.draws()
        );
        assert!(app.world().entity(who).contains::<Cooling>());
        assert!(
            !app.world().entity(who).contains::<Gathering>(),
            "the blessing is still gathering"
        );
        assert_eq!(castings(&app).len(), 1, "nothing was woven");
    }

    #[test]
    fn a_heal_pours_what_its_row_promises() {
        let (mut app, who) = ready();
        app.world_mut().write_message(Cast::on(who, Spell::Heal));
        app.update();

        let messages = app
            .world()
            .resource::<Messages<crate::actor::vitals::Mended>>();
        let poured: Vec<_> = messages.get_cursor().read(messages).copied().collect();
        assert_eq!(poured.len(), 1, "the heal mended nobody");
        assert_eq!(poured[0].who, who);
        assert_eq!(
            poured[0].amount,
            Spell::Heal.power() as u32 * crate::actor::stats::SCALE,
            "the heal and its row disagree about how much"
        );
    }

    fn friend(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                crate::actor::party::Ours,
                crate::actor::vitals::Health::new(100),
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    #[test]
    fn a_heal_is_laid_on_the_friend_it_was_aimed_at() {
        let (mut app, who) = ready();
        let ally = friend(&mut app, Vec2::new(Spell::Heal.reach() / 2.0, 0.0));
        app.world_mut().write_message(Cast {
            who,
            spell: Spell::Heal,
            at: Some(ally),
        });
        app.update();

        let messages = app
            .world()
            .resource::<Messages<crate::actor::vitals::Mended>>();
        let poured: Vec<_> = messages.get_cursor().read(messages).copied().collect();
        assert_eq!(poured.len(), 1, "the heal landed on nobody");
        assert_eq!(poured[0].who, ally, "the heal stayed on the caster");
        assert_eq!(poured[0].by, who, "the heal came from nowhere");
        assert!(
            poured[0].administered(),
            "a heal laid on a friend read as one cast on oneself"
        );
    }

    #[test]
    fn a_heal_does_not_reach_across_the_field() {
        let (mut app, who) = ready();
        let ally = friend(&mut app, Vec2::new(Spell::Heal.reach() * 2.0, 0.0));
        app.world_mut().write_message(Cast {
            who,
            spell: Spell::Heal,
            at: Some(ally),
        });
        app.update();

        assert_eq!(refusal(&app), Some(Fizzle::NoTarget));
        assert_eq!(held(&app, who, Spell::Heal), 2, "the rune went anyway");
    }

    /// Separate from the heal test: wards travel as `Bless`, heals as `Mended`.
    #[test]
    fn a_ward_is_laid_on_the_friend_it_was_aimed_at() {
        let (mut app, who) = ready();
        let ally = friend(&mut app, Vec2::new(Spell::HolyShield.reach() / 2.0, 0.0));
        assert!(Spell::HolyShield.lands_on_a_friend());
        app.world_mut().write_message(Cast {
            who,
            spell: Spell::HolyShield,
            at: Some(ally),
        });
        app.update();

        let messages = app.world().resource::<Messages<Bless>>();
        let blessed: Vec<_> = messages.get_cursor().read(messages).copied().collect();
        assert_eq!(blessed.len(), 1, "nobody was blessed");
        assert_eq!(blessed[0].target, ally, "the ward stayed on the caster");
    }

    #[test]
    fn a_ward_does_not_reach_across_the_field() {
        let (mut app, who) = ready();
        let ally = friend(&mut app, Vec2::new(Spell::HolyShield.reach() * 2.0, 0.0));
        app.world_mut().write_message(Cast {
            who,
            spell: Spell::HolyShield,
            at: Some(ally),
        });
        app.update();

        assert_eq!(refusal(&app), Some(Fizzle::NoTarget));
        assert_eq!(
            held(&app, who, Spell::HolyShield),
            2,
            "the rune went anyway"
        );
    }

    #[test]
    fn a_body_on_the_ground_casts_nothing() {
        let (mut app, who) = ready();
        app.world_mut()
            .entity_mut(who)
            .insert(crate::actor::downed::Downed::at(
                rareicon_world::WorldTime::default(),
            ));
        app.world_mut().write_message(Cast::on(who, Spell::Heal));
        app.update();

        assert_eq!(
            held(&app, who, Spell::Heal),
            2,
            "a body on the ground spent a rune"
        );
        assert_eq!(castings(&app).len(), 0, "a body on the ground cast a spell");
    }

    #[test]
    fn a_bolt_is_paid_for_at_once_and_thrown_later() {
        let (mut app, who) = ready();
        app.world_mut()
            .write_message(Cast::on(who, Spell::VenomBolt));
        app.update();

        assert_eq!(
            held(&app, who, Spell::VenomBolt),
            1,
            "the rune was not spent when the cast began"
        );
        assert!(
            app.world().entity(who).contains::<Gathering>(),
            "nothing is gathering"
        );
        assert!(castings(&app).is_empty(), "the bolt left before it formed");

        let said = wait(&mut app, Spell::VenomBolt.gathering());
        assert!(
            !app.world().entity(who).contains::<Gathering>(),
            "it never let go"
        );
        assert_eq!(said.len(), 1, "it was woven {} times", said.len());
        assert_eq!(said[0].spell, Spell::VenomBolt);
    }

    #[test]
    fn a_bolt_goes_where_it_was_pointed_when_it_let_go() {
        let (mut app, who) = ready();
        app.world_mut()
            .write_message(Cast::on(who, Spell::VenomBolt));
        app.update();

        app.insert_resource(Pointing(Some(Vec2::new(0.0, -100.0))));
        let said = wait(&mut app, Spell::VenomBolt.gathering());

        assert_eq!(
            said[0].toward,
            Vec2::NEG_Y,
            "it went where the cursor was three seconds ago"
        );
    }

    #[test]
    fn a_second_bolt_cannot_be_started_on_top_of_the_first() {
        // Without the refusal, two runes would be spent for one bolt.
        let (mut app, who) = ready();
        app.world_mut()
            .write_message(Cast::on(who, Spell::VenomBolt));
        app.update();
        app.world_mut()
            .write_message(Cast::on(who, Spell::VenomBolt));
        app.update();

        assert_eq!(refusal(&app), Some(Fizzle::Busy));
        assert_eq!(held(&app, who, Spell::VenomBolt), 1);
    }

    #[test]
    fn two_gathering_spells_in_one_frame_begin_only_the_first() {
        for (first, second) in [
            (Spell::VenomBolt, Spell::SummonMinion),
            (Spell::SummonMinion, Spell::VenomBolt),
        ] {
            let (mut app, who) = ready();
            let full = app.world().get::<Mana>(who).unwrap().now();
            app.world_mut().write_message(Cast::on(who, first));
            app.world_mut().write_message(Cast::on(who, second));
            app.update();

            assert_eq!(
                refusal(&app),
                Some(Fizzle::Busy),
                "{second:?} after {first:?}"
            );
            assert_eq!(app.world().get::<Gathering>(who).unwrap().spell, first);
            assert_eq!(held(&app, who, first), 1);
            assert_eq!(held(&app, who, second), 2, "{second:?} took its rune");
            assert_eq!(
                app.world().get::<Mana>(who).unwrap().now(),
                full - first.draws(),
                "{second:?} took its mana"
            );
            assert!(
                app.world().get::<Cooling>(who).unwrap().ready(second),
                "{second:?} is cooling down"
            );
            let said = wait(&mut app, first.gathering().max(second.gathering()));
            assert_eq!(said.len(), 1, "{} spells went off", said.len());
            assert_eq!(said[0].spell, first);
        }
    }

    #[test]
    fn a_shard_and_a_summoning_in_one_frame_are_both_cast() {
        let (mut app, who) = ready();
        app.world_mut().entity_mut(who).insert(wand());
        app.world_mut()
            .write_message(Cast::on(who, Spell::SummonMinion));
        app.world_mut()
            .write_message(Cast::on(who, Spell::IceShard));
        app.update();

        assert_eq!(refusal(&app), None);
        assert_eq!(castings(&app)[0].spell, Spell::IceShard);
        assert_eq!(
            app.world().get::<Gathering>(who).unwrap().spell,
            Spell::SummonMinion
        );
    }

    #[test]
    fn a_caster_who_died_mid_cast_throws_nothing() {
        let (mut app, who) = ready();
        app.world_mut()
            .write_message(Cast::on(who, Spell::VenomBolt));
        app.update();
        app.world_mut().entity_mut(who).insert(Dead);
        let said = wait(&mut app, Spell::VenomBolt.gathering());

        assert!(said.is_empty(), "a corpse finished its cast");
        assert!(!app.world().entity(who).contains::<Gathering>());
    }

    #[test]
    fn a_blessing_turns_nobody() {
        // Zero means keep facing, so a self-cast does not spin the character.
        let (mut app, who) = ready();
        app.world_mut()
            .write_message(Cast::on(who, Spell::HolyShield));
        app.update();

        assert_eq!(castings(&app)[0].toward, Vec2::ZERO);
    }

    #[test]
    fn a_cast_that_fizzled_announces_nothing_to_flourish_about() {
        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<Solids>();
        app.init_resource::<Pointing>();
        app.add_message::<Cast>()
            .add_message::<Bless>()
            .add_message::<crate::actor::vitals::Mended>()
            .add_message::<Fizzled>()
            .add_message::<Woven>()
            .add_systems(Update, (cast, let_go).chain());

        let who = app
            .world_mut()
            .spawn((
                Mana::new(100 * crate::actor::stats::SCALE),
                Transform::default(),
            ))
            .id();
        app.world_mut()
            .write_message(Cast::on(who, Spell::HolyShield));
        app.update();

        assert_eq!(refusal(&app), Some(Fizzle::NoRune));
        assert!(castings(&app).is_empty(), "an empty bag still flourished");
    }

    #[test]
    fn a_cursor_off_the_world_still_throws_the_bolt() {
        let (mut app, who) = ready();
        app.insert_resource(Pointing(None));
        app.world_mut()
            .write_message(Cast::on(who, Spell::VenomBolt));
        app.update();
        let said = wait(&mut app, Spell::VenomBolt.gathering());

        assert_eq!(said.len(), 1, "the bolt was eaten");
        assert_ne!(said[0].toward, Vec2::ZERO, "it was thrown nowhere");
    }

    #[test]
    fn the_last_rune_takes_its_square_with_it() {
        let mut bag = Bag::default();
        bag.take_in(Stack::Rune {
            spell: Spell::HolyShield,
            count: 1,
        });
        assert!(bag.spend(Spell::HolyShield));
        assert_eq!(bag.runes(Spell::HolyShield), 0);
        assert!(
            bag.slots.iter().all(Option::is_none),
            "an empty rune stack was left behind"
        );
        assert!(!bag.spend(Spell::HolyShield), "it spent a rune it had not");
    }

    #[test]
    fn every_spell_costs_what_its_row_says() {
        // A zero cost would mean the lookup fell back.
        for spell in SPELLS {
            assert!(spell.mana() > 0, "{} casts for free", spell.name());
            assert!(spell.cooldown() > 0.0, "{} has no cooldown", spell.name());
            assert!(!spell.name().is_empty());
        }
    }

    #[test]
    fn a_summoning_says_how_many_hours_its_minion_stays() {
        let told = Spell::SummonMinion.told();
        assert!(
            told.contains("stays 15 hours, or for good once it has been near you for 45s."),
            "{told}"
        );
    }

    #[test]
    fn a_summoning_with_a_minion_standing_costs_nothing_and_says_why() {
        for (full, refused) in [(None, false), (Some(false), false), (Some(true), true)] {
            let (mut app, who) = ready();
            if let Some(full) = full {
                app.insert_resource(MinionsFull(full));
            }
            let spell = Spell::SummonMinion;
            let runes = held(&app, who, spell);
            let mana = app.world().get::<Mana>(who).unwrap().now();
            app.world_mut().write_message(Cast::on(who, spell));
            app.update();

            let body = app.world().entity(who);
            assert_eq!(refusal(&app), refused.then_some(Fizzle::Standing));
            assert_eq!(body.contains::<Gathering>(), !refused);
            assert_eq!(body.contains::<Cooling>(), !refused);
            assert_eq!(held(&app, who, spell) == runes, refused);
            assert_eq!(body.get::<Mana>().unwrap().now() == mana, refused);
        }
    }

    #[test]
    fn a_blessing_lasts_as_long_as_the_world_says_rather_than_the_clock() {
        let shield = Spell::HolyShield;
        assert!(shield.minutes() > 0.0, "the blessing lasts no time at all");
        assert_eq!(
            shield.seconds(),
            rareicon_world::spells::real_seconds(shield.minutes())
        );
        assert!(Spell::VenomBolt.minutes() > 0.0);
    }

    #[test]
    fn walking_away_breaks_off_a_cast() {
        let (mut app, who) = ready();
        app.add_message::<Interrupted>()
            .add_systems(Update, break_off);
        app.world_mut()
            .entity_mut(who)
            .insert(Gathering::of(Spell::VenomBolt, 3.0));

        app.update();
        assert!(
            app.world().get::<Gathering>(who).is_some(),
            "a caster standing still lost the spell"
        );

        app.world_mut().entity_mut(who).insert(Velocity(Vec2::X));
        app.update();
        assert!(
            app.world().get::<Gathering>(who).is_none(),
            "walking away did not break the cast"
        );
    }

    #[test]
    fn a_broken_cast_says_so() {
        let (mut app, who) = ready();
        app.add_message::<Interrupted>()
            .add_systems(Update, break_off);
        app.world_mut()
            .entity_mut(who)
            .insert((Gathering::of(Spell::VenomBolt, 3.0), Velocity(Vec2::X)));
        app.update();

        let said = app.world().resource::<Messages<Interrupted>>();
        let mut read = said.get_cursor();
        let cut = read.read(said).next().expect("nothing was said about it");
        assert_eq!(cut.who, who);
        assert_eq!(cut.spell, Spell::VenomBolt);
    }

    #[test]
    fn every_spell_has_to_be_stood_still_for() {
        // When a spell may be cast on the move, move this into `docs/spelldb`.
        for spell in SPELLS {
            assert!(
                spell.holds_still(),
                "{} can be cast on the move, which no spell may be yet",
                spell.name()
            );
        }
    }

    #[test]
    fn a_spell_with_no_gathering_cannot_be_interrupted() {
        let (mut app, who) = ready();
        app.add_message::<Interrupted>()
            .add_systems(Update, break_off);
        app.world_mut().entity_mut(who).insert(Velocity(Vec2::X));
        app.update();

        assert_eq!(
            Spell::HolyShield.gathering(),
            0.0,
            "the instant spell now takes time, and this test is about the other kind"
        );
        assert!(app.world().get::<Gathering>(who).is_none());
    }
}
