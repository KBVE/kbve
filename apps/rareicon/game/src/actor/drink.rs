//! Drinks read their `docs/itemdb` rows through `rareicon_world::items`, the
//! rows the server pours by. A drink is only added once the game can honour
//! every bonus its row lists.

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drink {
    EctoCooler,
    Potion,
    Vitality,
    Elixir,
    Antidote,
    Mana,
    Rage,
    IronSkin,
    FireFlask,
}

use bevy::prelude::*;

impl Drink {
    pub const ALL: [Drink; 9] = [
        Drink::EctoCooler,
        Drink::Potion,
        Drink::Vitality,
        Drink::Elixir,
        Drink::Antidote,
        Drink::Mana,
        Drink::Rage,
        Drink::IronSkin,
        Drink::FireFlask,
    ];

    pub fn key(self) -> rareicon_world::items::ItemKey {
        use kbve_registry::item;
        match self {
            Drink::EctoCooler => item::ECTO_COOLER_DRANK_TYPE_95,
            Drink::Potion => item::POTION,
            Drink::Vitality => item::VITALITY_POTION,
            Drink::Elixir => item::ELIXIR,
            Drink::Antidote => item::ANTIDOTE,
            Drink::Mana => item::MANA_POTION,
            Drink::Rage => item::RAGE_DRAUGHT,
            Drink::IronSkin => item::IRON_SKIN_POTION,
            Drink::FireFlask => item::FIRE_FLASK,
        }
    }

    pub fn from_key(key: rareicon_world::items::ItemKey) -> Option<Drink> {
        Drink::ALL.into_iter().find(|drink| drink.key() == key)
    }

    pub fn name(self) -> &'static str {
        rareicon_world::items::get(self.key()).name.as_str()
    }

    /// Units are the row's points, not pool tenths.
    pub fn restores(self) -> Restores {
        let (health, energy) = rareicon_world::items::restores(self.key());
        Restores { health, energy }
    }

    pub fn stacks(self) -> bool {
        rareicon_world::items::stacks(self.key())
    }

    /// Sheet of the pack's `Drink` layer; baked by `tools/vessel.py`, which
    /// has baked only the one so far.
    pub fn vessel(self) -> u16 {
        2
    }

    /// What a square dyes the one vessel, so a bag of them reads at a glance.
    pub fn tint(self) -> Color {
        match self {
            Drink::EctoCooler => Color::WHITE,
            Drink::Potion => Color::srgb(1.0, 0.55, 0.55),
            Drink::Vitality => Color::srgb(1.0, 0.7, 0.85),
            Drink::Elixir => Color::srgb(1.0, 0.9, 0.5),
            Drink::Antidote => Color::srgb(0.6, 1.0, 0.6),
            Drink::Mana => Color::srgb(0.55, 0.65, 1.0),
            Drink::Rage => Color::srgb(1.0, 0.65, 0.35),
            Drink::IronSkin => Color::srgb(0.7, 0.75, 0.8),
            Drink::FireFlask => Color::srgb(1.0, 0.45, 0.2),
        }
    }

    /// Cells 0-11 of the `Drink` layer are empty; 12 is the vessel upright at the
    /// chest, facing the screen. See `memao::CLIPS`.
    pub fn frame(self) -> usize {
        12
    }

    /// Seconds.
    pub fn cooldown(self) -> f32 {
        rareicon_world::items::cooldown(self.key())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Restores {
    pub health: u32,
    pub energy: u32,
}

#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Drank {
    pub who: Entity,
    /// Differs from `who` only when administered, which is the one way a
    /// downed body can drink. See [`swallow`].
    pub by: Entity,
    pub what: Drink,
}

impl Drank {
    pub fn alone(who: Entity, what: Drink) -> Drank {
        Drank { who, by: who, what }
    }

    pub fn administered(self) -> bool {
        self.by != self.who
    }
}

/// On the drinker, not the drink: two drinks at once would fight over one
/// pair of hands.
#[derive(Component, Debug)]
pub struct Sipping(Timer);

fn swallow(
    mut drank: MessageReader<Drank>,
    mut commands: Commands,
    mut bodies: Query<(
        &mut crate::actor::vitals::Health,
        &mut crate::actor::vitals::Energy,
        &crate::actor::memao::Facing,
        &mut crate::actor::memao::Look,
        Option<&crate::actor::downed::Downed>,
    )>,
) {
    for sip in drank.read() {
        let Ok((mut health, mut energy, facing, mut look, down)) = bodies.get_mut(sip.who) else {
            continue;
        };
        // A downed body cannot drink its own, or going down stops needing
        // the party.
        if down.is_some() && !sip.administered() {
            continue;
        }
        // The row states points; pools count in tenths (`stats::SCALE`).
        let back = sip.what.restores();
        health.restore(back.health * crate::actor::stats::SCALE);
        energy.restore(back.energy * crate::actor::stats::SCALE);

        // Left on after drinking: the layer draws nothing outside the clip,
        // and removing it would make `refit` rebuild the figure for nothing.
        if look.showing("Drink") != Some(sip.what.vessel()) {
            *look = look.clone().wearing("Drink", sip.what.vessel());
        }
        if down.is_some() {
            commands
                .entity(sip.who)
                .remove::<crate::actor::downed::Downed>();
        }

        // The clip plays on the drinker; the cooldown lands on whoever
        // poured it.
        commands
            .entity(sip.who)
            .insert(crate::actor::memao::Working::drinking(*facing));
        commands.entity(sip.by).insert(Sipping(Timer::from_seconds(
            sip.what.cooldown(),
            TimerMode::Once,
        )));
    }
}

/// The bag is re-checked on arrival: the bottle may have been taken while
/// walking. Writes [`Drank`] so a handed-over bottle goes through [`swallow`].
fn administer(
    mut given: MessageWriter<Drank>,
    patients: Query<&Transform>,
    mut helpers: Query<
        (
            Entity,
            &Transform,
            &mut crate::ui::inventory::Bag,
            &crate::actor::duty::Job,
        ),
        (
            Without<Sipping>,
            Without<crate::actor::vitals::Dead>,
            Without<crate::actor::downed::Downed>,
        ),
    >,
) {
    let task = crate::actor::duty::Task::Aid;
    for (who, at, mut bag, working) in &mut helpers {
        let Some(them) = working.on_body(task) else {
            continue;
        };
        let Ok(there) = patients.get(them) else {
            continue;
        };
        if at
            .translation
            .truncate()
            .distance(there.translation.truncate())
            > task.reach()
        {
            continue;
        }
        let Some(what) = bag.carrying_drink() else {
            continue;
        };
        // Out of the bag before the message, so a bottle that could not be
        // taken out is a bottle nobody drank.
        if !bag.hand_out(crate::ui::inventory::Stack::Drink { what, count: 1 }) {
            continue;
        }
        given.write(Drank {
            who: them,
            by: who,
            what,
        });
    }
}

fn sipped(time: Res<Time>, mut commands: Commands, mut sipping: Query<(Entity, &mut Sipping)>) {
    for (who, mut left) in &mut sipping {
        if left.0.tick(time.delta()).just_finished() {
            commands.entity(who).remove::<Sipping>();
        }
    }
}

pub struct DrinkPlugin;

impl Plugin for DrinkPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Drank>()
            // `administer` first so a handed-over bottle is swallowed the
            // same frame.
            .add_systems(
                Update,
                (administer, swallow, sipped)
                    .chain()
                    .in_set(crate::GameSet::Simulate),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::memao::{Facing, Look, Working};
    use crate::actor::vitals::{Energy, Health};

    fn thirsty() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Drank>()
            .add_systems(Update, (swallow, sipped).chain());

        // In pool units (`stats::SCALE`); at the table's raw figures the
        // drink would cap out and measure nothing.
        let mut health = Health::new(45 * crate::actor::stats::SCALE);
        let mut energy = Energy::new(120 * crate::actor::stats::SCALE);
        health.take(30 * crate::actor::stats::SCALE);
        energy.take(50 * crate::actor::stats::SCALE);
        let who = app
            .world_mut()
            .spawn((health, energy, Facing::default(), Look::bare()))
            .id();
        (app, who)
    }

    #[test]
    fn a_drink_fills_what_it_says_it_fills() {
        let (mut app, who) = thirsty();
        let back = Drink::EctoCooler.restores();
        let before = {
            let body = app.world().entity(who);
            (
                body.get::<Health>().unwrap().now(),
                body.get::<Energy>().unwrap().now(),
            )
        };

        app.world_mut()
            .write_message(Drank::alone(who, Drink::EctoCooler));
        app.update();

        let body = app.world().entity(who);
        let scale = crate::actor::stats::SCALE;
        assert_eq!(
            body.get::<Health>().unwrap().now(),
            before.0 + back.health * scale
        );
        assert_eq!(
            body.get::<Energy>().unwrap().now(),
            before.1 + back.energy * scale
        );
    }

    #[test]
    fn drinking_is_played_and_the_vessel_is_held() {
        let (mut app, who) = thirsty();
        app.world_mut()
            .write_message(Drank::alone(who, Drink::EctoCooler));
        app.update();

        let body = app.world().entity(who);
        assert!(
            body.contains::<Working>(),
            "the drink was swallowed without being drunk"
        );
        assert_eq!(
            body.get::<Look>().unwrap().showing("Drink"),
            Some(Drink::EctoCooler.vessel()),
            "nothing was raised to the mouth"
        );
    }

    /// Asserted both ways, since either half alone passes with the rule removed.
    #[test]
    fn the_fallen_cannot_pick_themselves_up() {
        use crate::actor::downed::Downed;

        let (mut app, who) = thirsty();
        app.world_mut()
            .entity_mut(who)
            .insert(Downed::at(rareicon_world::WorldTime::default()));

        app.world_mut()
            .write_message(Drank::alone(who, Drink::EctoCooler));
        app.update();
        assert!(
            app.world().entity(who).contains::<Downed>(),
            "a body on the ground drank its own way back up"
        );

        let helper = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(Drank {
            who,
            by: helper,
            what: Drink::EctoCooler,
        });
        app.update();
        assert!(
            !app.world().entity(who).contains::<Downed>(),
            "being given a drink did not get them up"
        );
    }

    #[test]
    fn the_cooldown_lands_on_the_hands_that_poured() {
        use crate::actor::downed::Downed;

        let (mut app, who) = thirsty();
        app.world_mut()
            .entity_mut(who)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        let helper = app.world_mut().spawn_empty().id();

        app.world_mut().write_message(Drank {
            who,
            by: helper,
            what: Drink::EctoCooler,
        });
        app.update();

        assert!(
            app.world().entity(helper).contains::<Sipping>(),
            "the helper can pour a second bottle at once"
        );
        assert!(
            !app.world().entity(who).contains::<Sipping>(),
            "the rescued body is on a cooldown it did not ask for"
        );
    }

    /// Two drinks at once are two `Working` components fighting, which shows as
    /// a figure that twitches and never finishes the clip.
    #[test]
    fn a_body_that_has_just_drunk_is_still_drinking() {
        let (mut app, who) = thirsty();
        app.world_mut()
            .write_message(Drank::alone(who, Drink::EctoCooler));
        app.update();
        assert!(
            app.world().entity(who).contains::<Sipping>(),
            "nothing is stopping a second bottle"
        );
    }

    /// End to end, because a bug in either `duty::aid` or [`administer`] looks
    /// the same: a companion that walks over and does nothing.
    #[test]
    fn a_bottle_is_handed_over_at_arms_length() {
        use crate::actor::downed::Downed;
        use crate::actor::duty::{Job, Task};
        use crate::ui::inventory::{Bag, Stack};

        let (mut app, who) = thirsty();
        app.add_systems(Update, administer.before(swallow));
        app.world_mut().entity_mut(who).insert((
            Downed::at(rareicon_world::WorldTime::default()),
            Transform::default(),
        ));

        let mut bag = Bag::default();
        assert!(bag.take_in(Stack::Drink {
            what: Drink::EctoCooler,
            count: 1,
        }));
        let mut job = Job::default();
        job.take_up(Task::Aid, crate::actor::duty::Target::Body(who));
        let helper = app
            .world_mut()
            .spawn((
                bag,
                job,
                Transform::from_xyz(Task::Aid.reach() * 0.5, 0.0, 0.0),
            ))
            .id();

        app.update();

        assert!(
            !app.world().entity(who).contains::<Downed>(),
            "the bottle was never handed over"
        );
        assert!(
            app.world().entity(helper).contains::<Sipping>(),
            "the minute did not land on the hands that poured"
        );
        assert!(
            app.world()
                .entity(helper)
                .get::<Bag>()
                .unwrap()
                .carrying_drink()
                .is_none(),
            "the bottle was drunk and is still in the pocket"
        );
    }

    #[test]
    fn a_bottle_is_not_handed_over_from_a_distance() {
        use crate::actor::downed::Downed;
        use crate::actor::duty::{Job, Task};
        use crate::ui::inventory::{Bag, Stack};

        let (mut app, who) = thirsty();
        app.add_systems(Update, administer.before(swallow));
        app.world_mut().entity_mut(who).insert((
            Downed::at(rareicon_world::WorldTime::default()),
            Transform::default(),
        ));

        let mut bag = Bag::default();
        assert!(bag.take_in(Stack::Drink {
            what: Drink::EctoCooler,
            count: 1,
        }));
        let mut job = Job::default();
        job.take_up(Task::Aid, crate::actor::duty::Target::Body(who));
        app.world_mut().spawn((
            bag,
            job,
            Transform::from_xyz(Task::Aid.reach() * 4.0, 0.0, 0.0),
        ));

        app.update();

        assert!(
            app.world().entity(who).contains::<Downed>(),
            "somebody was reviving a friend from across the clearing"
        );
    }
}
