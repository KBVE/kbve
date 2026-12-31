//! Health, mana and energy on every living thing, and the one place blows are
//! resolved. Damage is requested with [`Hurt`] and resolved in [`strike`] so
//! guards, floors and death have a single implementation.

use bevy::prelude::*;
use rareicon_world::sheet::{RAGE_CALM, RAGE_COOLS, RAGE_DEALT, RAGE_TAKEN};

use crate::GameSet;
use crate::actor::player::{Gait, Velocity};
use crate::actor::stats::Stats;

pub use rareicon_world::fight::Guard;

/// Whole numbers; continuous drains keep their own remainder (see [`Exertion`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pool {
    most: u32,
    now: u32,
}

impl Pool {
    /// Only [`Rage`] starts empty.
    pub fn empty(most: u32) -> Self {
        Self {
            most: most.max(1),
            now: 0,
        }
    }

    pub fn new(most: u32) -> Self {
        Self {
            most: most.max(1),
            now: most.max(1),
        }
    }

    pub fn now(&self) -> u32 {
        self.now
    }

    pub fn most(&self) -> u32 {
        self.most
    }

    /// 0 to 1.
    #[allow(dead_code, reason = "nothing draws a health bar yet")]
    pub fn fraction(&self) -> f32 {
        self.now as f32 / self.most as f32
    }

    pub fn spent(&self) -> bool {
        self.now == 0
    }

    /// Returns what was actually taken, which can be less than asked.
    pub fn take(&mut self, amount: u32) -> u32 {
        let taken = amount.min(self.now);
        self.now -= taken;
        taken
    }

    /// Fills an empty pool too: refusing to once left a player who ran out of
    /// energy unable to recover it. Death is [`Dead`], not an empty pool.
    pub fn restore(&mut self, amount: u32) {
        self.now = (self.now + amount).min(self.most);
    }

    pub fn at(now: u32, most: u32) -> Self {
        let most = most.max(1);
        Self {
            most,
            now: now.min(most),
        }
    }

    /// Never below one. Clamps what is in it rather than subtracting, so a
    /// body already hurt below the old ceiling loses nothing more.
    pub fn narrow(&mut self, by: u32) {
        self.most = self.most.saturating_sub(by).max(1);
        self.now = self.now.min(self.most);
    }
}

/// Each pool is its own type so queries can tell them apart; a generic
/// `Pool<Kind>` would buy nothing but turbofish.
macro_rules! pool {
    ($(#[$note:meta])* $name:ident) => {
        $(#[$note])*
        #[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $name(pub Pool);

        impl $name {
            /// Every pool gets both constructors so the macro holds no game
            /// rules about which starts full.
            #[allow(dead_code, reason = "not every pool is started both ways")]
            pub fn new(most: u32) -> Self {
                Self(Pool::new(most))
            }

            #[allow(dead_code, reason = "not every pool is started both ways")]
            pub fn empty(most: u32) -> Self {
                Self(Pool::empty(most))
            }
        }

        impl std::ops::Deref for $name {
            type Target = Pool;
            fn deref(&self) -> &Pool {
                &self.0
            }
        }

        impl std::ops::DerefMut for $name {
            fn deref_mut(&mut self) -> &mut Pool {
                &mut self.0
            }
        }
    };
}

pool!(Health);
pool!(Mana);
pool!(Energy);
pool!(
    /// Starts empty, fills during a fight and drains after; the rage key spends it.
    Rage
);

/// Separate from [`Rage`] so anything else tied to fighting can share the clock.
#[derive(Component, Debug, Default)]
pub struct Temper {
    since: f32,
}

#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Hurt {
    pub target: Entity,
    pub amount: u32,
    /// `None` for the world itself (a fall, a fire).
    pub from: Option<Entity>,
    /// False for damage already inside the body, like a poison tick: a tick
    /// that raised a guard would make poison the best armour in the game.
    pub guarded: bool,
    /// False for what armour cannot be worn against. A blow is turned by plate;
    /// the ground at the bottom of a cliff is not, and the server charges for a
    /// fall in full -- see `rareicon-server`'s `movement`.
    pub soaked: bool,
}

/// A [`Hurt`] that got through the guard, hit something alive and did damage.
/// React to this, not to `Hurt`.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Struck {
    pub who: Entity,
    pub from: Option<Entity>,
    /// What was actually taken; can be less than asked.
    pub amount: u32,
}

/// In tenths, like every pool figure (`stats::SCALE`).
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Mended {
    pub who: Entity,
    /// Differs from `who` only when administered, which is what gets a downed
    /// body up. Same rule as `drink::Drank`.
    pub by: Entity,
    pub amount: u32,
}

impl Mended {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn alone(who: Entity, amount: u32) -> Mended {
        Mended {
            who,
            by: who,
            amount,
        }
    }

    pub fn administered(self) -> bool {
        self.by != self.who
    }
}

/// Carries the full value because the [`Health`] may be gone with the entity
/// by the time this is read.
#[derive(Event, Message, Debug, Clone, Copy)]
#[allow(dead_code, reason = "raised for combat to read; nothing does yet")]
pub struct Died {
    pub who: Entity,
    pub from: Option<Entity>,
    pub was: u32,
}

/// Energy per second. About eight and a half seconds from full; shorter made
/// every run end mid-field.
pub const SPRINT_COST: f32 = 14.0 * crate::actor::stats::SCALE as f32;

/// Energy recovery as a share of the pool per second: walking, standing,
/// sitting. [`CATCH_BREATH`] is the delay after the last stride, which stops a
/// sprint being free in bursts.
const WALKING_RECOVERY: f32 = 0.02;
const STANDING_RECOVERY: f32 = 0.06;
const SITTING_RECOVERY: f32 = 0.15;
const CATCH_BREATH: f32 = 0.8;

/// Put on and taken off by whatever drives the body (`player::rest` for the
/// player). No rig has a sitting pose yet; see [`SITTING_RECOVERY`].
#[derive(Component, Debug)]
pub struct Resting;

/// Seconds before anything recovers after running flat. Longer than
/// [`CATCH_BREATH`] so emptying the pool costs more than managing it.
const EXHAUSTED_PAUSE: f32 = 3.0;

/// Energy is being spent by something else (climbing), so [`breathe`] must not
/// count the body as standing still and recover it. See `scenery::climb`.
#[derive(Component, Debug)]
pub struct Straining;

/// The server owns this body's energy and `net::pools` copies it in, so the
/// offline rules that spend and refill it keep their hands off: run here too,
/// they are a frame of drift the copy then snaps back.
#[derive(Component, Debug)]
pub struct Mirrored;

/// Carried rather than read off `energy.spent()` because the penalty outlives
/// the empty pool. `ui::hud` flashes off it.
#[derive(Component, Debug)]
pub struct Winded(Timer);

impl Winded {
    fn new() -> Self {
        Self(Timer::from_seconds(EXHAUSTED_PAUSE, TimerMode::Once))
    }
}

/// Hysteresis: without it an exhausted runner flickers between run and walk
/// as single points come back.
pub const SPRINT_FLOOR: u32 = 12 * crate::actor::stats::SCALE;

/// Shared by the keys and `duty::march`. Asked of the pool rather than
/// [`Winded`], since the floor outlasts the penalty. No pool means infinite wind.
pub fn has_wind(gait: Gait, energy: Option<&Energy>) -> bool {
    let Some(energy) = energy else {
        return true;
    };
    match gait {
        Gait::Run => !energy.spent(),
        Gait::Walk => energy.now() >= SPRINT_FLOOR,
    }
}

/// Fractional remainders of whole-number pools, or per-frame drains would
/// round to nothing.
#[derive(Component, Debug, Default)]
pub struct Exertion {
    spent: f32,
    rested: f32,
    cooled: f32,
    mended: f32,
    drawn: f32,
}

use rareicon_world::sheet::through;

/// Worn and lent are counted apart so a blessing can take back exactly what
/// it lent, whatever happened to the worn part meanwhile. See [`rareicon_world::sheet::SOAKS`].
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Armor {
    /// Hide, shell or gear.
    worn: u32,
    /// Loaned by whatever is on it right now.
    lent: u32,
}

impl Armor {
    pub fn new(worn: u32) -> Self {
        Self { worn, lent: 0 }
    }

    pub fn total(self) -> u32 {
        self.worn.saturating_add(self.lent)
    }

    pub fn lend(&mut self, amount: u32) {
        self.lent = self.lent.saturating_add(amount);
    }

    /// Saturating: the caller is a timer running out, and must not panic.
    pub fn take_back(&mut self, amount: u32) {
        self.lent = self.lent.saturating_sub(amount);
    }
}

/// Opt-in, set by [`take_offence`]: filtering on `With<Health>` made boulders
/// and minions targets. A creature is an enemy once it has traded a blow.
#[derive(Component, Debug)]
pub struct Hostile;

/// A pool that means "work left in it", not life. Anything looking for a
/// fight filters this out, or companions attack boulders.
#[derive(Component, Debug)]
pub struct Inanimate;

/// Either direction of a blow between ours and theirs makes theirs hostile,
/// which is what lets the world start neutral. Never removed, so a companion
/// does not drop its guard mid-fight.
fn take_offence(
    mut commands: Commands,
    mut blows: MessageReader<Hurt>,
    ours: Query<(), With<crate::actor::party::Ours>>,
    // Alive and not already angry; see [`Inanimate`].
    fightable: Query<(), (With<Health>, Without<Inanimate>, Without<Hostile>)>,
) {
    for blow in blows.read() {
        let Some(from) = blow.from else {
            continue;
        };
        // A blow between two of our own is a mistake, not a declaration.
        let theirs = match (ours.contains(blow.target), ours.contains(from)) {
            (true, false) => from,
            (false, true) => blow.target,
            _ => continue,
        };
        if fightable.contains(theirs) {
            commands.entity(theirs).insert(Hostile);
        }
    }
}

/// E.g. a worm below ground: it exists but cannot be hit. Kept up to date by
/// whoever owns the creature, so `combat`, `duty::close_in` and `minion` need
/// not know about burrows.
#[derive(Component, Debug)]
pub struct Hidden;

/// Never removed here.
#[derive(Component, Debug)]
pub struct Dead;

pub struct VitalsPlugin;

impl Plugin for VitalsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Hurt>()
            .add_message::<Struck>()
            .add_message::<Died>()
            .add_message::<Mended>()
            // In `Simulate`, so blows resolve against this frame's positions.
            .add_systems(
                Update,
                // `mended` after `strike`, so a same-frame heal is capped against
                // the pool after the blow.
                (recover, strike, mended, mend, take_offence)
                    .chain()
                    .in_set(GameSet::Simulate),
            )
            // `wind` after everything that could spend energy this frame:
            // a stride in `breathe`, and a swing back in `Input`.
            .add_systems(Update, (breathe, wind).chain().in_set(GameSet::Movement))
            .add_systems(
                Update,
                (rouse, cool)
                    .chain()
                    .after(strike)
                    .in_set(GameSet::Simulate),
            );
    }
}

type Breathing = (
    Entity,
    &'static Velocity,
    &'static Gait,
    &'static mut Energy,
    &'static mut Exertion,
    Option<&'static mut Winded>,
    Option<&'static Resting>,
    Option<&'static Straining>,
);

fn breathe(
    time: Res<Time>,
    mut commands: Commands,
    mut runners: Query<Breathing, Without<Mirrored>>,
) {
    let delta = time.delta_secs();
    for (who, velocity, gait, mut energy, mut exertion, winded, resting, straining) in &mut runners
    {
        let running = *gait == Gait::Run && velocity.0 != Vec2::ZERO;

        if running {
            exertion.rested = 0.0;
            exertion.spent += SPRINT_COST * delta;
            let whole = exertion.spent.floor();
            exertion.spent -= whole;
            // Only when a whole point is due: touching the pool marks it
            // changed, and [`wind`] reads exactly that.
            if whole >= 1.0 {
                energy.take(whole as u32);
            }
            continue;
        }

        // The remainder is kept through the penalty; it was already earned.
        if let Some(mut winded) = winded {
            exertion.rested = 0.0;
            if !winded.0.tick(time.delta()).is_finished() {
                continue;
            }
            commands.entity(who).remove::<Winded>();
        }

        // Climbing is not resting; whatever strains does its own spending.
        if straining.is_some() {
            exertion.rested = 0.0;
            continue;
        }

        exertion.rested += delta;
        if exertion.rested < CATCH_BREATH {
            continue;
        }
        let share = match (resting.is_some(), velocity.0 == Vec2::ZERO) {
            (true, _) => SITTING_RECOVERY,
            (false, true) => STANDING_RECOVERY,
            (false, false) => WALKING_RECOVERY,
        };
        exertion.spent += share * energy.most() as f32 * delta;
        let whole = exertion.spent.floor();
        exertion.spent -= whole;
        if whole >= 1.0 {
            energy.restore(whole as u32);
        }
    }
}

/// Off [`Struck`], so a guarded blow feeds nobody's temper. The target gains
/// more than the attacker; see [`RAGE_TAKEN`].
fn rouse(mut landed: MessageReader<Struck>, mut bodies: Query<(&mut Rage, &mut Temper)>) {
    for blow in landed.read() {
        if let Ok((mut rage, mut temper)) = bodies.get_mut(blow.who) {
            rage.restore(blow.amount * RAGE_TAKEN);
            temper.since = 0.0;
        }
        if let Some(from) = blow.from
            && let Ok((mut rage, mut temper)) = bodies.get_mut(from)
        {
            rage.restore(blow.amount * RAGE_DEALT);
            temper.since = 0.0;
        }
    }
}

fn cool(time: Res<Time>, mut bodies: Query<(&mut Rage, &mut Temper, &mut Exertion)>) {
    let delta = time.delta_secs();
    for (mut rage, mut temper, mut exertion) in &mut bodies {
        temper.since += delta;
        if temper.since < RAGE_CALM || rage.spent() {
            continue;
        }
        // Its own remainder, so rage and energy cannot spend each other's fractions.
        exertion.cooled += RAGE_COOLS * rage.most() as f32 * delta;
        let whole = exertion.cooled.floor();
        exertion.cooled -= whole;
        if whole >= 1.0 {
            rage.take(whole as u32);
        }
    }
}

type JustSpent = (Changed<Energy>, Without<Winded>, Without<Mirrored>);

/// Separate from [`breathe`] because swings spend energy too. Fires only on a
/// change to empty, via change detection, which fires on any `&mut` access:
/// anything that spends or restores must leave the pool untouched when it has
/// no whole point to move, or the penalty restarts forever.
fn wind(mut commands: Commands, flat: Query<(Entity, &Energy), JustSpent>) {
    for (who, energy) in &flat {
        if energy.spent() {
            commands.entity(who).insert(Winded::new());
        }
    }
}

/// Only a mend administered by someone else gets a downed body up, matching
/// `drink::swallow`; self-healing up would make going down trivial.
pub(crate) fn mended(
    mut commands: Commands,
    mut poured: MessageReader<Mended>,
    mut bodies: Query<(&mut Health, Option<&crate::actor::downed::Downed>), Without<Dead>>,
) {
    for pour in poured.read() {
        let Ok((mut health, down)) = bodies.get_mut(pour.who) else {
            continue;
        };
        health.restore(pour.amount);
        if down.is_some() && pour.administered() {
            commands
                .entity(pour.who)
                .remove::<crate::actor::downed::Downed>();
        }
    }
}

/// Health and mana only; energy has its own situational rule in [`breathe`].
/// Dead bodies get nothing back, and a body whose pools are the server's is
/// left to the copy: mended here, it was written twice a frame and reported
/// changed on every frame it stood short.
fn mend(time: Res<Time>, mut bodies: Query<Mending, (Without<Dead>, Without<Mirrored>)>) {
    let delta = time.delta_secs();
    for (stats, mut health, mut mana, mut exertion) in &mut bodies {
        // Fractions are carried, or a rate below one a second is nothing.
        exertion.mended += stats.hp_regen.max(0.0) * crate::actor::stats::SCALE as f32 * delta;
        let whole = exertion.mended.floor();
        if whole >= 1.0 {
            exertion.mended -= whole;
            if health.now() < health.most() {
                health.restore(whole as u32);
            }
        }

        exertion.drawn += stats.mp_regen.max(0.0) * crate::actor::stats::SCALE as f32 * delta;
        let whole = exertion.drawn.floor();
        if whole >= 1.0 {
            exertion.drawn -= whole;
            if mana.now() < mana.most() {
                mana.restore(whole as u32);
            }
        }
    }
}

type Mending = (
    &'static Stats,
    &'static mut Health,
    &'static mut Mana,
    &'static mut Exertion,
);

fn recover(time: Res<Time>, mut commands: Commands, mut guarded: Query<(Entity, &mut Guard)>) {
    for (entity, mut guard) in &mut guarded {
        guard.tick(time.delta_secs());
        if guard.spent() {
            commands.entity(entity).remove::<Guard>();
        }
    }
}

/// The one place blows resolve: guards, armour, going down and death.
pub(crate) fn strike(
    mut commands: Commands,
    // Bodies hit this frame. Guards go on via `Commands`, which land after the
    // system, so without this a whole swarm lands in one frame despite [`CROWD`].
    mut already: Local<std::collections::HashSet<Entity>>,
    mut blows: MessageReader<Hurt>,
    mut landed: MessageWriter<Struck>,
    mut deaths: MessageWriter<Died>,
    clock: Option<Res<crate::world::clock::Clock>>,
    // Not a body whose health the server keeps: online this would take the
    // points off locally and `net::bodies::follow_health` would put them back
    // a system later, and in between a blow the server refused reads as a
    // death.
    mut bodies: Query<
        (
            &mut Health,
            Option<&Armor>,
            Option<&Stats>,
            Option<&mut Guard>,
            Option<&Dead>,
            Option<&crate::actor::party::PartyMember>,
            Option<&crate::actor::downed::Downed>,
        ),
        Without<Mirrored>,
    >,
    storeys: Query<&rareicon_world::structures::Storey>,
    places: Query<&Transform>,
) {
    already.clear();
    let now = clock
        .as_ref()
        .map_or_else(Default::default, |clock| clock.0);
    let level = |who| {
        let at = places.get(who).ok()?.translation.truncate();
        Some(rareicon_world::structures::Level::of(
            at,
            storeys.get(who).ok().copied(),
            now,
        ))
    };
    for blow in blows.read() {
        if let Some(from) = blow.from
            && level(from)
                .zip(level(blow.target))
                .is_some_and(|(from, on)| !from.fights(&on))
        {
            continue;
        }
        // Gone: streamed out, or killed and despawned earlier in this batch.
        let Ok((mut health, armor, stats, mut guard, dead, party, downed)) =
            bodies.get_mut(blow.target)
        else {
            continue;
        };
        if dead.is_some() {
            continue;
        }
        if blow.guarded
            && (already.contains(&blow.target)
                || guard
                    .as_ref()
                    .is_some_and(|guard| guard.turns_away(blow.from.map(Entity::to_bits))))
        {
            continue;
        }
        // `defense` (the body) and [`Armor`] (worn or lent) add up; they are
        // kept apart so a blessing can take back exactly what it lent.
        let turned = match blow.soaked {
            true => {
                armor.map_or(0, |armor| armor.total()) + stats.map_or(0, |stats| stats.toughness())
            }
            false => 0,
        };
        let amount = through(blow.amount, turned);
        let taken = health.take(amount);
        if taken == 0 {
            continue;
        }

        if blow.guarded {
            already.insert(blow.target);
            // Updated in place so a second attacker does not wipe the first
            // one's window.
            match guard.as_mut() {
                Some(guard) => guard.landed(blow.from.map(Entity::to_bits)),
                None => {
                    let mut fresh = Guard::default();
                    fresh.landed(blow.from.map(Entity::to_bits));
                    commands.entity(blow.target).insert(fresh);
                }
            }
        }
        landed.write(Struck {
            who: blow.target,
            from: blow.from,
            amount: taken,
        });
        if !health.spent() {
            continue;
        }
        // The party goes down instead of dying; see `actor::downed`.
        if crate::actor::downed::goes_down(party.is_some(), downed.is_some()) {
            health.restore(rareicon_world::downed::DOWN_AT);
            commands
                .entity(blow.target)
                .insert(crate::actor::downed::Downed::at(
                    clock
                        .as_ref()
                        .map_or_else(Default::default, |clock| clock.0),
                ));
            continue;
        }
        commands
            .entity(blow.target)
            .remove::<crate::actor::downed::Downed>();
        commands.entity(blow.target).insert(Dead);
        deaths.write(Died {
            who: blow.target,
            from: blow.from,
            was: health.most(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::fight::{CROWD, RECOVERY};

    #[test]
    fn taking_damage_never_goes_past_nothing() {
        let mut health = Health::new(10);
        assert_eq!(health.take(4), 4);
        assert_eq!(health.now(), 6);

        assert_eq!(health.take(9), 6);
        assert!(health.spent());
        assert_eq!(health.now(), 0);

        assert_eq!(health.take(3), 0);
    }

    #[test]
    fn healing_stops_at_full() {
        let mut health = Health::new(10);
        health.take(3);
        health.restore(99);
        assert_eq!(health.now(), health.most());
    }

    #[test]
    fn an_empty_pool_can_be_filled_again() {
        // Regression: `restore` once refused to add to an empty pool, so
        // spent energy never came back.
        let mut energy = Energy::new(60);
        energy.take(60);
        assert!(energy.spent());
        energy.restore(9);
        assert_eq!(energy.now(), 9, "an empty pool refused to fill");
    }

    #[test]
    fn a_run_is_seen_through_and_then_waited_out() {
        let mut energy = Energy::new(120);
        assert!(has_wind(Gait::Run, Some(&energy)));
        energy.take(119);
        assert!(has_wind(Gait::Run, Some(&energy)), "a run gave up early");

        energy.take(1);
        assert!(!has_wind(Gait::Run, Some(&energy)));
        assert!(!has_wind(Gait::Walk, Some(&energy)));
        energy.restore(SPRINT_FLOOR - 1);
        assert!(
            !has_wind(Gait::Walk, Some(&energy)),
            "a walker set off again under the floor"
        );
        energy.restore(1);
        assert!(has_wind(Gait::Walk, Some(&energy)));

        assert!(has_wind(Gait::Run, None));
    }

    #[test]
    fn what_is_dead_stays_dead_by_marker_rather_than_by_arithmetic() {
        let (mut app, body) = arena(4);
        hit(&mut app, body, 4);
        assert!(app.world().get::<Dead>(body).is_some());

        app.world_mut().get_mut::<Health>(body).unwrap().restore(4);
        assert!(
            app.world().get::<Dead>(body).is_some(),
            "topping a corpse up brought it back"
        );

        let mut time = app.world_mut().resource_mut::<Time>();
        time.advance_by(std::time::Duration::from_secs_f32(RECOVERY + 0.01));
        app.update();
        hit(&mut app, body, 1);
        assert_eq!(left(&app, body), 4, "a corpse took a blow");
    }

    #[test]
    fn a_fraction_runs_from_nothing_to_one() {
        let mut health = Health::new(8);
        assert_eq!(health.fraction(), 1.0);
        health.take(4);
        assert_eq!(health.fraction(), 0.5);
        health.take(4);
        assert_eq!(health.fraction(), 0.0);
    }

    #[test]
    fn nothing_is_born_with_no_health_at_all() {
        assert_eq!(Health::new(0).most(), 1);
        assert!(!Health::new(0).spent());
    }

    fn arena(most: u32) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_message::<Hurt>()
            .add_message::<Struck>()
            .add_message::<Died>()
            .add_systems(Update, (recover, strike).chain());
        let body = app.world_mut().spawn(Health::new(most)).id();
        (app, body)
    }

    fn hit(app: &mut App, target: Entity, amount: u32) {
        app.world_mut().write_message(Hurt {
            target,
            amount,
            from: None,
            guarded: true,
            soaked: true,
        });
        app.update();
    }

    fn left(app: &App, body: Entity) -> u32 {
        app.world().get::<Health>(body).expect("a body").now()
    }

    /// Regression: a single guard against the world meant twenty attackers
    /// landed what two did.
    #[test]
    fn a_crowd_lands_more_than_one_enemy_does() {
        let (mut app, body) = arena(200);
        let one = app.world_mut().spawn_empty().id();
        let two = app.world_mut().spawn_empty().id();

        // Sent a frame apart, since the crowd floor would stop the second.
        let bite = |app: &mut App, from: Entity| {
            app.world_mut().write_message(Hurt {
                target: body,
                amount: 5,
                from: Some(from),
                guarded: true,
                soaked: true,
            });
        };

        bite(&mut app, one);
        app.update();
        let after_one = left(&app, body);
        assert_eq!(after_one, 195, "the first bite did not land");

        // Clears the crowd floor but not either attacker's own window.
        let wait = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(CROWD + 0.01));
            app.update();
            // Once: the step stands until it is set again, and every update
            // after would count it over.
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::ZERO);
        };
        wait(&mut app);
        bite(&mut app, two);
        app.update();
        assert!(
            left(&app, body) < after_one,
            "a second attacker was turned away by the first one's guard"
        );

        wait(&mut app);
        let before = left(&app, body);
        bite(&mut app, one);
        app.update();
        assert_eq!(
            left(&app, body),
            before,
            "an attacker landed twice inside its own recovery"
        );
    }

    /// Per-attacker windows alone would let twenty blows land at once; see [`CROWD`].
    #[test]
    fn a_swarm_cannot_land_all_at_once() {
        let (mut app, body) = arena(500);
        let swarm: Vec<Entity> = (0..20)
            .map(|_| app.world_mut().spawn_empty().id())
            .collect();
        for who in &swarm {
            app.world_mut().write_message(Hurt {
                target: body,
                amount: 5,
                from: Some(*who),
                guarded: true,
                soaked: true,
            });
        }
        app.update();
        assert_eq!(
            left(&app, body),
            495,
            "a swarm landed more than one blow in a single frame"
        );
    }

    #[test]
    fn running_spends_energy_and_standing_still_gives_it_back() {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_systems(Update, breathe);
        let runner = app
            .world_mut()
            .spawn((
                Velocity(Vec2::new(1.0, 0.0)),
                Gait::Run,
                Energy::new(60 * crate::actor::stats::SCALE),
                Exertion::default(),
            ))
            .id();

        let left = |app: &App| app.world().get::<Energy>(runner).unwrap().now();
        let run_for = |app: &mut App, seconds: f32| {
            // Small steps, so a remainder rounded away would show.
            for _ in 0..(seconds * 10.0) as u32 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(std::time::Duration::from_secs_f32(0.1));
                app.update();
            }
        };

        run_for(&mut app, 2.0);
        let after = left(&app);
        assert!(
            after < 60 * crate::actor::stats::SCALE,
            "running cost nothing at all"
        );
        assert!(
            (60 * crate::actor::stats::SCALE - after) as f32 >= SPRINT_COST * 1.5,
            "two seconds of running cost {} of {SPRINT_COST} a second",
            60 * crate::actor::stats::SCALE - after
        );

        if let Some(mut gait) = app.world_mut().get_mut::<Gait>(runner) {
            *gait = Gait::Walk;
        }
        app.world_mut().get_mut::<Velocity>(runner).unwrap().0 = Vec2::ZERO;
        let winded = left(&app);
        run_for(&mut app, 0.5);
        assert_eq!(left(&app), winded, "it got its breath back instantly");

        run_for(&mut app, 3.0);
        assert!(left(&app) > winded, "it never recovered");
    }

    #[test]
    fn running_flat_out_costs_three_seconds_before_anything_comes_back() {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_systems(Update, (breathe, wind).chain());
        let runner = app
            .world_mut()
            .spawn((
                Velocity(Vec2::new(1.0, 0.0)),
                Gait::Run,
                Energy::new(60),
                Exertion::default(),
            ))
            .id();
        let left = |app: &App| app.world().get::<Energy>(runner).unwrap().now();
        let run_for = |app: &mut App, seconds: f32| {
            for _ in 0..(seconds * 10.0) as u32 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(std::time::Duration::from_secs_f32(0.1));
                app.update();
            }
        };

        let empties_in = 120.0 / SPRINT_COST;
        run_for(&mut app, empties_in + 1.0);
        assert_eq!(
            left(&app),
            0,
            "sixty energy outlasted {empties_in} seconds of running"
        );
        assert!(
            app.world().get::<Winded>(runner).is_some(),
            "running to nothing cost nothing"
        );

        // Longer than `CATCH_BREATH`, which would otherwise have started recovery.
        app.world_mut().get_mut::<Gait>(runner).unwrap();
        *app.world_mut().get_mut::<Gait>(runner).unwrap() = Gait::Walk;
        app.world_mut().get_mut::<Velocity>(runner).unwrap().0 = Vec2::ZERO;
        run_for(&mut app, EXHAUSTED_PAUSE - 0.5);
        assert_eq!(left(&app), 0, "the penalty was not served");
        assert!(app.world().get::<Winded>(runner).is_some());

        run_for(&mut app, 1.0);
        assert!(
            app.world().get::<Winded>(runner).is_none(),
            "the penalty outlasted its own timer"
        );
        run_for(&mut app, 3.0);
        let back = left(&app);
        assert!(back > 0, "nothing came back after the penalty");
        assert!(back < 60, "it came back all at once");

        // Refill time comes from the rate; see [`STANDING_RECOVERY`].
        run_for(&mut app, 1.0 / STANDING_RECOVERY + 2.0);
        assert_eq!(left(&app), 60, "it never filled up again");
    }

    #[test]
    fn a_pool_nothing_happened_to_is_not_marked_as_changed() {
        // Change detection fires on `&mut`, not on the value moving, so a
        // zero-point recovery must not touch the pool. See [`wind`].
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_systems(Update, breathe);
        let body = app
            .world_mut()
            .spawn((
                Velocity(Vec2::ZERO),
                Gait::Walk,
                Energy::new(60),
                Exertion::default(),
            ))
            .id();
        app.world_mut().get_mut::<Energy>(body).unwrap().take(60);
        app.update();

        // Too short a frame for a whole point of a sixty-point pool.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(CATCH_BREATH + 0.01));
        app.update();
        let before = app.world().last_change_tick();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(0.004));
        app.update();

        let now = app.world_mut().change_tick();
        let changed = app
            .world()
            .entity(body)
            .get_ref::<Energy>()
            .expect("a body")
            .last_changed();
        assert!(
            !changed.is_newer_than(before, now),
            "a frame that put nothing back still marked the pool changed"
        );
    }

    #[test]
    fn a_penalty_is_served_once_rather_than_restarted_every_frame() {
        // The pool is still empty the frame the penalty lifts; checking
        // "is empty" instead of "just emptied" would reapply it forever.
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_systems(Update, (breathe, wind).chain());
        let body = app
            .world_mut()
            .spawn((
                Velocity(Vec2::ZERO),
                Gait::Walk,
                Energy::new(10),
                Exertion::default(),
            ))
            .id();
        app.world_mut().get_mut::<Energy>(body).unwrap().take(10);
        app.update();
        assert!(app.world().get::<Winded>(body).is_some());

        let needed = EXHAUSTED_PAUSE + CATCH_BREATH + 1.0 / STANDING_RECOVERY + 1.0;
        for _ in 0..(needed * 10.0) as u32 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(0.1));
            app.update();
        }
        assert!(app.world().get::<Winded>(body).is_none());
        assert_eq!(app.world().get::<Energy>(body).unwrap().now(), 10);
    }

    #[test]
    fn a_pool_the_server_owns_is_neither_spent_nor_refilled_here() {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_systems(Update, (breathe, wind).chain());
        let runner = app
            .world_mut()
            .spawn((
                Velocity(Vec2::new(1.0, 0.0)),
                Gait::Run,
                Energy::new(60),
                Exertion::default(),
                Mirrored,
            ))
            .id();
        let flat = app
            .world_mut()
            .spawn((
                Velocity(Vec2::ZERO),
                Gait::Walk,
                Energy::new(60),
                Exertion::default(),
                Mirrored,
            ))
            .id();
        app.world_mut().get_mut::<Energy>(flat).unwrap().take(60);

        for _ in 0..50 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(0.1));
            app.update();
        }
        assert_eq!(app.world().get::<Energy>(runner).unwrap().now(), 60);
        assert_eq!(app.world().get::<Energy>(flat).unwrap().now(), 0);
        assert!(
            app.world().get::<Winded>(flat).is_none(),
            "winded by the offline rule rather than the server's"
        );
    }

    #[test]
    fn a_swing_that_empties_the_pool_is_punished_like_a_sprint() {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_systems(Update, wind);
        let body = app.world_mut().spawn(Energy::new(8)).id();
        app.update();
        assert!(app.world().get::<Winded>(body).is_none(), "born winded");

        app.world_mut().get_mut::<Energy>(body).unwrap().take(8);
        app.update();
        assert!(app.world().get::<Winded>(body).is_some());
    }

    #[test]
    fn sitting_beats_standing_beats_walking_it_off() {
        let back = |resting: bool, moving: bool| -> u32 {
            let mut app = App::new();
            app.init_resource::<Time>();
            app.add_systems(Update, (breathe, wind).chain());
            let mut body = app.world_mut().spawn((
                Velocity(if moving {
                    Vec2::new(1.0, 0.0)
                } else {
                    Vec2::ZERO
                }),
                Gait::Walk,
                Energy::new(60),
                Exertion::default(),
            ));
            if resting {
                body.insert(Resting);
            }
            let body = body.id();
            app.world_mut().get_mut::<Energy>(body).unwrap().take(40);

            // A tenth at a time so the sub-point remainder is exercised.
            for _ in 0..((CATCH_BREATH + 2.0) * 10.0) as u32 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(std::time::Duration::from_secs_f32(0.1));
                app.update();
            }
            app.world().get::<Energy>(body).unwrap().now() - 20
        };

        let (sitting, standing, walking) =
            (back(true, false), back(false, false), back(false, true));
        assert!(
            sitting > standing,
            "sitting ({sitting}) was no better than standing ({standing})"
        );
        assert!(
            standing > walking,
            "standing ({standing}) was no better than walking ({walking})"
        );
        assert!(walking > 0, "walking it off gave nothing back at all");
    }

    #[test]
    fn what_comes_back_is_a_share_of_the_body_rather_than_a_flat_rate() {
        let filled = |most: u32| -> f32 {
            let mut app = App::new();
            app.init_resource::<Time>();
            app.add_systems(Update, (breathe, wind).chain());
            let body = app
                .world_mut()
                .spawn((
                    Velocity(Vec2::ZERO),
                    Gait::Walk,
                    Energy::new(most),
                    Exertion::default(),
                ))
                .id();
            app.world_mut().get_mut::<Energy>(body).unwrap().take(most);
            // Past the exhaustion penalty this take earned.
            for _ in 0..((EXHAUSTED_PAUSE + CATCH_BREATH + 4.0) * 10.0) as u32 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(std::time::Duration::from_secs_f32(0.1));
                app.update();
            }
            let energy = app.world().get::<Energy>(body).unwrap();
            energy.fraction()
        };

        let (small, large) = (filled(20), filled(200));
        assert!(
            (small - large).abs() < 0.1,
            "a small pool filled to {small} and a large one to {large}"
        );
    }

    fn tempers() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_message::<Hurt>()
            .add_message::<Struck>()
            .add_message::<Died>()
            .add_systems(Update, (recover, strike, rouse, cool).chain());
        let body = app
            .world_mut()
            .spawn((
                Health::new(40),
                Rage::empty(100),
                Temper::default(),
                Exertion::default(),
            ))
            .id();
        (app, body)
    }

    fn rage(app: &App, body: Entity) -> u32 {
        app.world().get::<Rage>(body).expect("a body").now()
    }

    #[test]
    fn a_body_is_born_calm() {
        let (app, body) = tempers();
        assert_eq!(rage(&app, body), 0);
        assert_eq!(Rage::empty(100).most(), 100);
    }

    #[test]
    fn taking_a_blow_works_up_more_rage_than_landing_one() {
        let (mut app, target) = tempers();
        let swinger = app
            .world_mut()
            .spawn((
                Rage(Pool::empty(100)),
                Temper::default(),
                Exertion::default(),
            ))
            .id();

        app.world_mut().write_message(Hurt {
            target,
            amount: 3,
            from: Some(swinger),
            guarded: true,
            soaked: true,
        });
        app.update();

        assert_eq!(rage(&app, target), 3 * RAGE_TAKEN);
        assert_eq!(rage(&app, swinger), 3 * RAGE_DEALT);
        assert!(
            rage(&app, target) > rage(&app, swinger),
            "the one being hit is no angrier than the one hitting"
        );
    }

    #[test]
    fn a_blow_that_missed_angers_nobody() {
        let (mut app, body) = tempers();
        hit(&mut app, body, 2);
        let after_one = rage(&app, body);
        assert!(after_one > 0);

        hit(&mut app, body, 2);
        assert_eq!(
            rage(&app, body),
            after_one,
            "a guarded blow raised a temper"
        );
    }

    #[test]
    fn rage_drains_once_the_fighting_stops_but_not_between_swings() {
        let (mut app, body) = tempers();
        hit(&mut app, body, 5);
        let worked_up = rage(&app, body);

        let wait = |app: &mut App, seconds: f32| {
            for _ in 0..(seconds * 10.0) as u32 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(std::time::Duration::from_secs_f32(0.1));
                app.update();
            }
        };

        wait(&mut app, RAGE_CALM - 1.0);
        assert_eq!(rage(&app, body), worked_up, "it cooled between swings");

        wait(&mut app, 2.0);
        assert!(rage(&app, body) < worked_up, "it never cooled at all");
        wait(&mut app, 1.0 / RAGE_COOLS + 2.0);
        assert_eq!(rage(&app, body), 0, "it never emptied");
    }

    #[test]
    fn rage_stops_at_the_top_of_its_own_bar() {
        let (mut app, body) = tempers();
        for _ in 0..40 {
            app.world_mut().get_mut::<Rage>(body).unwrap().restore(9);
        }
        let rage = app.world().get::<Rage>(body).unwrap();
        assert_eq!(rage.now(), rage.most());
    }

    #[test]
    fn a_sprint_runs_out_and_the_floor_is_above_nothing() {
        assert!(SPRINT_FLOOR > 0, "an empty runner can start running again");
        assert!(
            SPRINT_FLOOR as f32 > SPRINT_COST / 10.0,
            "the floor is less than a frame of running"
        );
        // The empty-pool penalty must outlast the ordinary pause, or running
        // flat out is the cheapest way to use energy.
        assert!(EXHAUSTED_PAUSE > CATCH_BREATH);
    }

    #[test]
    fn a_blow_lands_once_and_the_next_one_is_guarded() {
        let (mut app, body) = arena(10);

        hit(&mut app, body, 3);
        assert_eq!(left(&app, body), 7);
        assert!(app.world().get::<Guard>(body).is_some(), "no guard was set");

        hit(&mut app, body, 3);
        assert_eq!(left(&app, body), 7, "the guard let a blow through");
    }

    #[test]
    fn the_guard_runs_out_and_the_next_blow_lands() {
        let (mut app, body) = arena(10);
        hit(&mut app, body, 3);

        // `Time` does not advance on its own in a test app.
        let mut time = app.world_mut().resource_mut::<Time>();
        time.advance_by(std::time::Duration::from_secs_f32(RECOVERY + 0.01));
        app.update();
        assert!(
            app.world().get::<Guard>(body).is_none(),
            "the guard outlasted its own timer"
        );

        hit(&mut app, body, 3);
        assert_eq!(left(&app, body), 4);
    }

    #[test]
    fn only_a_blow_that_gets_through_is_a_blow_that_landed() {
        let (mut app, body) = arena(10);

        // One cursor across both blows: a fresh cursor starts at the oldest
        // buffered message (messages live two frames) and would count the
        // first blow twice.
        let mut reader = app.world().resource::<Messages<Struck>>().get_cursor();
        let mut landed = |app: &App| -> Vec<Struck> {
            reader
                .read(app.world().resource::<Messages<Struck>>())
                .copied()
                .collect()
        };

        hit(&mut app, body, 3);
        let first = landed(&app);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].amount, 3);

        hit(&mut app, body, 3);
        assert!(landed(&app).is_empty(), "a guarded blow reported a hit");
    }

    #[test]
    fn what_landed_is_what_was_taken_rather_than_what_was_asked_for() {
        let (mut app, body) = arena(2);
        hit(&mut app, body, 7);
        let messages = app.world().resource::<Messages<Struck>>();
        let mut reader = messages.get_cursor();
        let landed: Vec<Struck> = reader.read(messages).copied().collect();
        assert_eq!(landed[0].amount, 2, "a blow reported damage nothing took");
    }

    #[test]
    fn running_out_raises_a_death_once_and_marks_the_body() {
        let (mut app, body) = arena(4);
        hit(&mut app, body, 9);

        assert_eq!(left(&app, body), 0);
        assert!(
            app.world().get::<Dead>(body).is_some(),
            "the body is not dead"
        );

        let deaths = app.world().resource::<Messages<Died>>();
        let mut reader = deaths.get_cursor();
        let raised: Vec<Died> = reader.read(deaths).copied().collect();
        assert_eq!(raised.len(), 1, "{} deaths for one body", raised.len());
        assert_eq!(raised[0].who, body);
        assert_eq!(raised[0].was, 4, "the death forgot what it was worth");
    }

    #[test]
    fn the_dead_are_not_hit_again() {
        let (mut app, body) = arena(4);
        // Counted as raised: messages live two frames, so the first death
        // would be gone by the end.
        let mut reader = app.world().resource::<Messages<Died>>().get_cursor();
        let mut deaths = 0;

        hit(&mut app, body, 4);
        deaths += reader
            .read(app.world().resource::<Messages<Died>>())
            .count();

        let mut time = app.world_mut().resource_mut::<Time>();
        time.advance_by(std::time::Duration::from_secs_f32(RECOVERY + 0.01));
        app.update();

        hit(&mut app, body, 4);
        deaths += reader
            .read(app.world().resource::<Messages<Died>>())
            .count();
        assert_eq!(
            deaths, 1,
            "something died twice, which is one time too many"
        );
    }

    #[test]
    fn a_blow_at_something_that_is_gone_is_not_an_error() {
        let (mut app, body) = arena(10);
        app.world_mut().entity_mut(body).despawn();
        hit(&mut app, body, 3);
    }

    #[test]
    fn a_blow_for_nothing_does_not_start_a_guard() {
        // Otherwise a zero-damage attack would buy the target a window of
        // safety from everything else.
        let (mut app, body) = arena(10);
        hit(&mut app, body, 0);
        assert!(app.world().get::<Guard>(body).is_none());
        assert_eq!(left(&app, body), 10);
    }
}

#[cfg(test)]
mod sheet_tests {
    use super::*;
    use crate::actor::stats::Embody;

    fn arena() -> App {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_message::<Hurt>()
            .add_message::<Struck>()
            .add_message::<Died>()
            .add_systems(Update, (strike, mend).chain());
        app
    }

    #[test]
    fn a_bodys_own_toughness_blunts_a_blow_the_way_armour_does() {
        let mut app = arena();
        let sheet = Stats {
            max_hp: 40,
            defense: 2,
            ..Stats::NOTHING
        };
        let who = app.world_mut().spawn(sheet.bundle()).id();

        app.world_mut().write_message(Hurt {
            target: who,
            amount: 5 * crate::actor::stats::SCALE,
            from: None,
            guarded: false,
            soaked: true,
        });
        app.update();

        let left = app.world().entity(who).get::<Health>().unwrap().now();
        assert_eq!(
            40 * crate::actor::stats::SCALE - left,
            25,
            "two points of defence turned aside nothing"
        );
    }

    #[test]
    fn armour_is_not_worn_against_the_ground() {
        let mut app = arena();
        let sheet = Stats {
            max_hp: 40,
            defense: 2,
            ..Stats::NOTHING
        };
        let who = app.world_mut().spawn(sheet.bundle()).id();

        app.world_mut().write_message(Hurt {
            target: who,
            amount: 5 * crate::actor::stats::SCALE,
            from: None,
            guarded: false,
            soaked: false,
        });
        app.update();

        let left = app.world().entity(who).get::<Health>().unwrap().now();
        assert_eq!(
            40 * crate::actor::stats::SCALE - left,
            5 * crate::actor::stats::SCALE,
            "a fall was turned aside by armour the server does not know about"
        );
    }

    #[test]
    fn a_share_of_every_blow_gets_through_however_well_armoured() {
        for amount in 1..400u32 {
            for armor in 0..2000u32 {
                let through = through(amount, armor);
                assert!(through > 0, "{amount} against {armor} armour vanished");
                assert!(through <= amount, "armour made a blow worse");
            }
        }
    }

    #[test]
    fn more_armour_is_never_worth_nothing() {
        for amount in [20u32, 50, 200] {
            let mut last = through(amount, 0);
            let mut ever_fell = false;
            for armor in 1..=200u32 {
                let now = through(amount, armor);
                assert!(now <= last, "more armour let more through");
                ever_fell |= now < last;
                last = now;
            }
            assert!(ever_fell, "armour did nothing at all to a blow of {amount}");
        }
        // Including past where the old subtraction floor flattened out.
        assert!(
            through(50, 200) < through(50, 100),
            "armour stopped counting once it was large"
        );
    }

    #[test]
    fn a_crowd_and_a_duel_are_blunted_by_the_same_share() {
        for armor in [0u32, 10, 20, 30, 50, 100] {
            let one = through(200, armor);
            let ten: u32 = (0..10).map(|_| through(20, armor)).sum();
            let drift = one.abs_diff(ten) as f32 / one.max(1) as f32;
            // Not zero: each of ten small blows loses a little more to
            // truncation than one big one. A seventh is what the scale allows.
            assert!(
                drift < 0.15,
                "at {armor} armour, one blow of 200 lands for {one} \
                 and ten of 20 for {ten}"
            );
        }
    }

    #[test]
    fn a_heavier_blow_is_worth_more_whatever_it_lands_on() {
        for armor in 0..40u32 {
            let mut worst = 0;
            for amount in 1..40u32 {
                let through = through(amount, armor);
                assert!(
                    through >= worst,
                    "against {armor} armour, {amount} did less than a smaller blow"
                );
                worst = through;
            }
            // Strictly more, or the scale is flat however monotonic.
            assert!(through(39, armor) > through(1, armor));
        }
    }

    #[test]
    fn what_is_worn_and_what_the_body_is_add_up() {
        let mut app = arena();
        let sheet = Stats {
            max_hp: 40,
            defense: 2,
            armor: 3,
            ..Stats::NOTHING
        };
        let who = app.world_mut().spawn(sheet.bundle()).id();

        app.world_mut().write_message(Hurt {
            target: who,
            amount: 9 * crate::actor::stats::SCALE,
            from: None,
            guarded: false,
            soaked: true,
        });
        app.update();

        let left = app.world().entity(who).get::<Health>().unwrap().now();
        // Five armour against a blow of nine leaves a bit over a quarter. See [`rareicon_world::sheet::SOAKS`].
        assert_eq!(
            40 * crate::actor::stats::SCALE - left,
            25,
            "worn and lent did not add up"
        );
    }

    #[test]
    fn a_sheet_that_asks_for_nothing_back_gets_nothing_back() {
        // A default trickle would heal every worm in the world.
        let mut app = arena();
        let sheet = Stats {
            max_hp: 10,
            ..Stats::NOTHING
        };
        let who = app.world_mut().spawn(sheet.bundle()).id();
        app.world_mut()
            .entity_mut(who)
            .get_mut::<Health>()
            .unwrap()
            .take(5 * crate::actor::stats::SCALE);

        for _ in 0..20 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(0.5));
            app.update();
        }
        assert_eq!(
            app.world().entity(who).get::<Health>().unwrap().now(),
            5 * crate::actor::stats::SCALE
        );
    }

    #[test]
    fn mana_comes_back_at_the_rate_the_sheet_states() {
        let mut app = arena();
        let sheet = Stats {
            max_hp: 20,
            max_mp: 30,
            mp_regen: 0.5,
            ..Stats::NOTHING
        };
        let who = app.world_mut().spawn(sheet.bundle()).id();
        app.world_mut()
            .entity_mut(who)
            .get_mut::<Mana>()
            .unwrap()
            .take(10 * crate::actor::stats::SCALE);

        for _ in 0..20 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(0.5));
            app.update();
        }
        assert_eq!(
            app.world().entity(who).get::<Mana>().unwrap().now(),
            25 * crate::actor::stats::SCALE
        );
    }

    #[test]
    fn a_body_the_server_mends_is_not_mended_here() {
        let mut app = arena();
        let sheet = Stats {
            max_hp: 20,
            hp_regen: 5.0,
            ..Stats::NOTHING
        };
        let who = app.world_mut().spawn((sheet.bundle(), Mirrored)).id();
        app.world_mut()
            .get_mut::<Health>(who)
            .unwrap()
            .take(10 * crate::actor::stats::SCALE);

        for _ in 0..10 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(0.5));
            app.update();
        }
        assert_eq!(
            app.world().get::<Health>(who).unwrap().now(),
            10 * crate::actor::stats::SCALE,
            "the client mended what the server owns"
        );
    }

    #[test]
    fn a_corpse_gets_nothing_back() {
        let mut app = arena();
        let sheet = Stats {
            max_hp: 20,
            max_mp: 20,
            hp_regen: 5.0,
            mp_regen: 5.0,
            ..Stats::NOTHING
        };
        let who = app.world_mut().spawn(sheet.bundle()).id();
        {
            let mut body = app.world_mut().entity_mut(who);
            // One point, in pool units.
            body.get_mut::<Health>()
                .unwrap()
                .take(19 * crate::actor::stats::SCALE);
            body.insert(Dead);
        }

        for _ in 0..10 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(0.5));
            app.update();
        }
        assert_eq!(
            app.world().entity(who).get::<Health>().unwrap().now(),
            crate::actor::stats::SCALE,
            "a corpse healed itself"
        );
    }

    fn field() -> App {
        let mut app = App::new();
        app.add_message::<Hurt>().add_systems(Update, take_offence);
        app
    }

    fn hit(app: &mut App, target: Entity, from: Option<Entity>) {
        app.world_mut().write_message(Hurt {
            target,
            amount: 1,
            from,
            guarded: false,
            soaked: true,
        });
        app.update();
    }

    fn angry(app: &App, who: Entity) -> bool {
        app.world().entity(who).contains::<Hostile>()
    }

    #[test]
    fn nothing_is_an_enemy_for_having_a_body() {
        let mut app = field();
        let worm = app.world_mut().spawn(Health::new(4)).id();
        app.update();
        assert!(
            !angry(&app, worm),
            "a worm minding its own business is an enemy"
        );
    }

    #[test]
    fn a_creature_we_hit_is_an_enemy_from_then_on() {
        let mut app = field();
        let us = app
            .world_mut()
            .spawn((Health::new(10), crate::actor::party::Ours))
            .id();
        let worm = app.world_mut().spawn(Health::new(4)).id();

        hit(&mut app, worm, Some(us));
        assert!(angry(&app, worm), "we swung at it and it did not mind");
        assert!(!angry(&app, us), "we became our own enemy");
    }

    #[test]
    fn a_creature_that_hits_us_is_an_enemy_from_then_on() {
        let mut app = field();
        let us = app
            .world_mut()
            .spawn((Health::new(10), crate::actor::party::Ours))
            .id();
        let worm = app.world_mut().spawn(Health::new(4)).id();

        hit(&mut app, us, Some(worm));
        assert!(angry(&app, worm), "it bit us and is not hostile");
    }

    #[test]
    fn a_stone_never_takes_it_personally() {
        let mut app = field();
        let us = app
            .world_mut()
            .spawn((Health::new(10), crate::actor::party::Ours))
            .id();
        let stone = app.world_mut().spawn((Health::new(3), Inanimate)).id();

        hit(&mut app, stone, Some(us));
        assert!(!angry(&app, stone), "a boulder has taken up arms");
    }

    #[test]
    fn two_of_ours_trading_blows_is_a_mistake_rather_than_a_declaration() {
        // Friendly fire must not turn the party on itself.
        let mut app = field();
        let one = app
            .world_mut()
            .spawn((Health::new(10), crate::actor::party::Ours))
            .id();
        let other = app
            .world_mut()
            .spawn((Health::new(10), crate::actor::party::Ours))
            .id();

        hit(&mut app, other, Some(one));
        assert!(!angry(&app, one));
        assert!(!angry(&app, other), "the party declared war on itself");
    }

    #[test]
    fn the_world_itself_is_nobody_to_be_angry_with() {
        let mut app = field();
        let us = app
            .world_mut()
            .spawn((Health::new(10), crate::actor::party::Ours))
            .id();
        hit(&mut app, us, None);
        assert!(!angry(&app, us));
    }

    /// Both halves asserted, since either alone passes with the rule removed.
    #[test]
    fn mending_fills_a_pool_and_lifts_nobody() {
        use crate::actor::downed::Downed;

        let mut app = App::new();
        app.add_message::<Mended>().add_systems(Update, mended);
        let mut health = Health::new(100);
        health.take(80);
        let who = app
            .world_mut()
            .spawn((health, Downed::at(rareicon_world::WorldTime::default())))
            .id();

        app.world_mut().write_message(Mended::alone(who, 30));
        app.update();

        assert_eq!(
            app.world().entity(who).get::<Health>().unwrap().now(),
            50,
            "the pour did not land"
        );
        assert!(
            app.world().entity(who).contains::<Downed>(),
            "a body healed its own way off the ground"
        );
    }

    /// Both halves asserted, since either alone passes with the rule removed.
    /// Mirrors `drink::swallow`.
    #[test]
    fn being_mended_by_another_pair_of_hands_gets_you_up() {
        use crate::actor::downed::Downed;

        let mut app = App::new();
        app.add_message::<Mended>().add_systems(Update, mended);
        let mut health = Health::new(100);
        health.take(99);
        let who = app
            .world_mut()
            .spawn((health, Downed::at(rareicon_world::WorldTime::default())))
            .id();
        let helper = app.world_mut().spawn_empty().id();

        app.world_mut().write_message(Mended {
            who,
            by: helper,
            amount: 30,
        });
        app.update();

        assert!(
            !app.world().entity(who).contains::<Downed>(),
            "being mended by somebody else did not get them up"
        );
    }
}
