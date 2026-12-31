//! A body in a band -- a party, a squad, a warship's stick; see `band` --
//! goes down rather than dying: `rareicon_world::downed` holds the rule and
//! both ends read it.
//!
//! Going down happens in `combat::land`, where the blow is. What is here is
//! what follows: bleeding out, being lifted by somebody of the same band, and
//! the whole band going over once nobody in it is left standing. Each of the
//! three ends in health at nought, which is `session::fall`'s, so dying and
//! getting back up are still the rule they were.

use bevy::prelude::*;
use mmorpg_net::Health;
use mmorpg_net::dim2::{Downed, Position};
use rareicon_world::downed::{LIFT_REACH, Lifting};

use crate::band::{Band, InBand};
use crate::session::Fallen;

pub struct DownedPlugin;

impl Plugin for DownedPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(forget_the_fall).add_systems(
            FixedUpdate,
            (bleed_out, pick_up, the_last_one_down)
                .chain()
                .after(crate::combat::land),
        );
    }
}

/// The player's body that put this one on the ground, whose kill it is.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct DownedBy(pub(crate) Entity);

/// Whoever put this one on the ground, player or not: who its death is told
/// as, where nobody finished it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct FlooredBy(pub(crate) Entity);

/// A body on the ground runs out of time and dies where it lies.
fn bleed_out(
    hours: Option<Res<crate::hours::Hours>>,
    mut commands: Commands,
    mut down: Query<(Entity, &Downed, &mut Health)>,
    mut kills: crate::combat::Kills,
) {
    let now = crate::combat::now_of(hours.as_deref());
    for (who, downed, mut health) in down.iter_mut() {
        if !downed.bled_out(now) {
            continue;
        }
        health.current = 0;
        kills.went_over(&mut commands, who);
        commands.entity(who).remove::<Downed>();
    }
}

/// The lift and the kill are of one fall, and go when the body is up or gone.
fn forget_the_fall(up: On<Remove<Downed>>, mut commands: Commands) {
    if let Ok(mut body) = commands.get_entity(up.entity) {
        body.remove::<(Lifting, DownedBy, FlooredBy)>();
    }
}

/// Who can lift a body: anybody of its band on their feet.
type Helper = (&'static Position, Option<&'static Health>);

/// A body on the ground, the band it is in, and how far along a lift is.
type Lying = (
    Entity,
    &'static Position,
    &'static InBand,
    Option<&'static mut Lifting>,
    &'static mut Health,
);

/// Somebody of the same band standing over a downed body for long enough
/// gets it up. Any one in reach will do and more do not lift faster; stepping
/// away starts the lift over. Only the body's own band is asked, by the
/// relationship, rather than every body there is.
fn pick_up(
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    bands: Query<&Band>,
    helpers: Query<Helper, (Without<Downed>, Without<Fallen>)>,
    // Carried, it is set down before anybody can stand over it.
    mut down: Query<Lying, (With<Downed>, Without<crate::bear::BorneBy>)>,
) {
    for (who, at, band, lifting, mut health) in down.iter_mut() {
        let reached = bands.get(band.0).is_ok_and(|band| {
            band.iter().any(|mate| {
                helpers.get(mate).is_ok_and(|(there, alive)| {
                    alive.is_none_or(|health| !health.is_dead())
                        && there.0.distance(at.0) <= LIFT_REACH
                })
            })
        });
        let done = match (lifting, reached) {
            (Some(mut lifting), _) => lifting.lift(time.delta_secs(), reached),
            (None, true) => {
                let mut lifting = Lifting::default();
                let done = lifting.lift(time.delta_secs(), true);
                commands.entity(who).insert(lifting);
                done
            }
            (None, false) => false,
        };
        if !done {
            continue;
        }
        let up = Downed::helped_up(u32::from(health.max));
        health.restore(up);
        commands.entity(who).remove::<Downed>();
    }
}

/// A band with nobody left on their feet goes over together: there is nobody
/// to come for them. Asked of the bands somebody is down in, and of nobody
/// on a tick where nobody is.
fn the_last_one_down(
    mut commands: Commands,
    bands: Query<&Band>,
    standing: Query<&Health, Without<Downed>>,
    mut down: Query<(Entity, &InBand, &mut Health), With<Downed>>,
    mut kills: crate::combat::Kills,
) {
    if down.is_empty() {
        return;
    }
    let mut over = Vec::new();
    for (_, band, _) in down.iter() {
        if over.contains(&band.0) {
            continue;
        }
        let someone_up = bands.get(band.0).is_ok_and(|band| {
            band.iter()
                .any(|mate| standing.get(mate).is_ok_and(|health| !health.is_dead()))
        });
        if !someone_up {
            over.push(band.0);
        }
    }
    for (who, band, mut health) in down.iter_mut() {
        if over.contains(&band.0) {
            health.current = 0;
            kills.went_over(&mut commands, who);
            commands.entity(who).remove::<Downed>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::Landed;
    use mmorpg_net::PlayerId;
    use mmorpg_net::dim2::Companion;
    use rareicon_world::downed::{BLEEDS_OUT, HELPED_UP, LIFTS_IN};

    fn field() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, crate::band::BandPlugin))
            .init_resource::<crate::hours::Hours>()
            .add_message::<Landed>()
            .add_systems(
                FixedUpdate,
                (
                    crate::combat::recover,
                    crate::combat::land,
                    bleed_out,
                    pick_up,
                    the_last_one_down,
                )
                    .chain(),
            );
        app
    }

    fn tick(app: &mut App, seconds: f32) {
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        for _ in 0..(seconds / step).ceil() as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut()
                .resource_mut::<crate::hours::Hours>()
                .0
                .elapsed += f64::from(step);
            app.world_mut().run_schedule(FixedUpdate);
            app.world_mut().flush();
        }
    }

    fn player(app: &mut App, id: u64, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((PlayerId(id), Position(at), Health::full(100)))
            .id()
    }

    fn companion(app: &mut App, owner: u64, slot: u8, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Companion {
                    owner: PlayerId(owner),
                    slot,
                },
                Position(at),
                Health::full(100),
            ))
            .id()
    }

    fn floor(app: &mut App, who: Entity) {
        let from = app.world_mut().spawn_empty().id();
        floored_by(app, from, who);
    }

    fn floored_by(app: &mut App, from: Entity, who: Entity) {
        app.world_mut().write_message(Landed {
            from,
            on: who,
            hurt: 5000,
            venom: None,
            bleed: None,
        });
        tick(app, 0.0001);
    }

    fn health(app: &App, who: Entity) -> u16 {
        app.world().get::<Health>(who).unwrap().current
    }

    fn down(app: &App, who: Entity) -> bool {
        app.world().get::<Downed>(who).is_some()
    }

    /// A party member at nought goes down and waits for somebody, rather than
    /// dying and rising whole.
    #[test]
    fn running_out_puts_a_party_member_down_rather_than_under() {
        let mut app = field();
        let who = player(&mut app, 1, Vec2::ZERO);
        companion(&mut app, 1, 1, Vec2::new(500.0, 0.0));
        floor(&mut app, who);
        assert!(down(&app, who), "they died outright");
        assert_eq!(health(&app, who), rareicon_world::downed::DOWN_AT as u16);

        tick(&mut app, rareicon_world::fight::RECOVERY);
        floor(&mut app, who);
        assert!(!down(&app, who), "a second blow left them on the ground");
        assert_eq!(health(&app, who), 0, "a second blow did not finish them");
    }

    #[test]
    fn a_creature_simply_dies() {
        let mut app = field();
        let beast = app
            .world_mut()
            .spawn((Position(Vec2::ZERO), Health::full(100)))
            .id();
        floor(&mut app, beast);
        assert!(!down(&app, beast));
        assert_eq!(health(&app, beast), 0);
    }

    #[test]
    fn a_body_left_on_the_ground_bleeds_out() {
        let mut app = field();
        let who = player(&mut app, 1, Vec2::ZERO);
        companion(&mut app, 1, 1, Vec2::new(500.0, 0.0));
        floor(&mut app, who);
        tick(&mut app, BLEEDS_OUT * 0.9);
        assert!(down(&app, who), "it bled out early");
        tick(&mut app, BLEEDS_OUT * 0.2);
        assert!(!down(&app, who));
        assert_eq!(health(&app, who), 0, "it never bled out");
    }

    #[test]
    fn a_friend_standing_over_them_gets_them_up() {
        let mut app = field();
        let who = player(&mut app, 1, Vec2::ZERO);
        let friend = companion(&mut app, 1, 1, Vec2::new(500.0, 0.0));
        // Somebody else's companion is no help.
        companion(&mut app, 2, 1, Vec2::new(LIFT_REACH / 2.0, 0.0));
        floor(&mut app, who);
        tick(&mut app, LIFTS_IN * 2.0);
        assert!(down(&app, who), "a stranger lifted them");

        app.world_mut().get_mut::<Position>(friend).unwrap().0 = Vec2::new(LIFT_REACH / 2.0, 0.0);
        tick(&mut app, LIFTS_IN * 0.5);
        assert!(down(&app, who), "lifted early");
        tick(&mut app, LIFTS_IN * 0.6);
        assert!(!down(&app, who), "never lifted");
        let most = app.world().get::<Health>(who).unwrap().max;
        let up = (f32::from(most) * HELPED_UP).ceil() as u16;
        assert!(health(&app, who) >= up, "got up at {}", health(&app, who));
    }

    #[test]
    fn the_last_one_down_takes_the_party_over() {
        let mut app = field();
        let who = player(&mut app, 1, Vec2::ZERO);
        let friend = companion(&mut app, 1, 1, Vec2::new(500.0, 0.0));
        let stranger = player(&mut app, 2, Vec2::new(-500.0, 0.0));
        floor(&mut app, who);
        assert!(down(&app, who));
        floor(&mut app, friend);
        tick(&mut app, 0.1);
        for body in [who, friend] {
            assert_eq!(health(&app, body), 0, "somebody is still waiting");
            assert!(!down(&app, body));
        }
        assert_eq!(health(&app, stranger), 100, "another party went over too");
    }

    fn scout(app: &mut App, squad: Entity, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((InBand(squad), Position(at), Health::full(100)))
            .id()
    }

    #[test]
    fn a_scout_goes_down_and_its_squad_gets_it_up() {
        let mut app = field();
        let squad = app.world_mut().spawn_empty().id();
        let fallen = scout(&mut app, squad, Vec2::ZERO);
        scout(&mut app, squad, Vec2::new(LIFT_REACH * 0.5, 0.0));
        floor(&mut app, fallen);
        assert!(down(&app, fallen), "a scout died outright");
        tick(&mut app, LIFTS_IN + 0.1);
        assert!(!down(&app, fallen), "its squad left it lying");
        assert!(health(&app, fallen) > 1);
    }

    #[test]
    fn nobody_of_another_band_lifts_a_scout() {
        let mut app = field();
        let squad = app.world_mut().spawn_empty().id();
        let fallen = scout(&mut app, squad, Vec2::ZERO);
        scout(&mut app, squad, Vec2::new(LIFT_REACH * 40.0, 0.0));
        player(&mut app, 9, Vec2::new(LIFT_REACH * 0.5, 0.0));
        floor(&mut app, fallen);
        tick(&mut app, LIFTS_IN + 0.1);
        assert!(down(&app, fallen), "a stranger got a scout up");
    }

    fn told_field() -> App {
        let mut app = field();
        app.add_observer(forget_the_fall)
            .add_message::<crate::quests::Did>();
        app
    }

    /// A link, and the player's body it controls.
    fn hunter(app: &mut App) -> (Entity, Entity) {
        let link = app.world_mut().spawn_empty().id();
        let body = app
            .world_mut()
            .spawn(lightyear::prelude::ControlledBy {
                owner: link,
                lifetime: default(),
            })
            .id();
        (link, body)
    }

    fn goblin(app: &mut App, band: Entity, at: Vec2) -> Entity {
        let who = scout(app, band, at);
        let row = rareicon_world::sheet::NpcId::of("goblin-scout");
        app.world_mut()
            .entity_mut(who)
            .insert(mmorpg_net::NpcId(row.0));
        who
    }

    /// A goblin, and a mate of its band too far off to lift it.
    fn two_goblins(app: &mut App) -> (Entity, Entity) {
        let band = app.world_mut().spawn_empty().id();
        let one = goblin(app, band, Vec2::ZERO);
        (one, goblin(app, band, Vec2::new(LIFT_REACH * 40.0, 0.0)))
    }

    /// Whose kills have been told since last asked, each of a goblin.
    fn killers(app: &mut App) -> Vec<Entity> {
        let killed = rareicon_world::quests::Deed::Killed("goblin-scout".into());
        app.world_mut()
            .resource_mut::<Messages<crate::quests::Did>>()
            .drain()
            .map(|did| {
                assert_eq!(did.deed, killed);
                did.link
            })
            .collect()
    }

    #[test]
    fn a_party_put_down_by_a_creature_is_told_which() {
        let mut app = told_field();
        let who = player(&mut app, 1, Vec2::ZERO);
        let friend = companion(&mut app, 1, 1, Vec2::new(500.0, 0.0));
        let slime = app.world_mut().spawn_empty().id();
        floored_by(&mut app, slime, who);
        floored_by(&mut app, slime, friend);
        tick(&mut app, 0.1);
        for body in [who, friend] {
            assert_eq!(health(&app, body), 0, "somebody is still waiting");
            assert_eq!(
                app.world().get::<crate::session::SlainBy>(body).copied(),
                Some(crate::session::SlainBy(slime))
            );
        }
        assert!(killers(&mut app).is_empty(), "a slime was paid for a kill");
    }

    #[test]
    fn a_body_that_bleeds_out_is_its_downers_kill_once() {
        let mut app = told_field();
        let (link, me) = hunter(&mut app);
        let (foe, _) = two_goblins(&mut app);
        floored_by(&mut app, me, foe);
        assert!(down(&app, foe));
        tick(&mut app, BLEEDS_OUT * 0.9);
        assert!(killers(&mut app).is_empty(), "downing was a kill");
        tick(&mut app, BLEEDS_OUT);
        assert_eq!(health(&app, foe), 0, "it never bled out");
        assert_eq!(killers(&mut app), [link]);
    }

    #[test]
    fn a_body_another_player_finishes_is_its_downers_kill_once() {
        let mut app = told_field();
        let (link, me) = hunter(&mut app);
        let (_, other) = hunter(&mut app);
        let (foe, _) = two_goblins(&mut app);
        floored_by(&mut app, me, foe);
        assert!(down(&app, foe));
        tick(&mut app, rareicon_world::fight::RECOVERY);
        floored_by(&mut app, other, foe);
        assert_eq!(health(&app, foe), 0, "it was not finished");
        assert_eq!(killers(&mut app), [link]);
        tick(&mut app, BLEEDS_OUT * 1.1);
        assert!(killers(&mut app).is_empty(), "told twice");
    }

    #[test]
    fn a_band_gone_over_is_each_bodys_downers_kill_once() {
        let mut app = told_field();
        let (one, me) = hunter(&mut app);
        let (two, other) = hunter(&mut app);
        let (first, last) = two_goblins(&mut app);
        floored_by(&mut app, me, first);
        assert!(killers(&mut app).is_empty());
        floored_by(&mut app, other, last);
        for body in [first, last] {
            assert_eq!(health(&app, body), 0, "somebody is still waiting");
        }
        tick(&mut app, BLEEDS_OUT * 1.1);
        let mut told = killers(&mut app);
        told.sort();
        let mut both = [one, two];
        both.sort();
        assert_eq!(told, both);
    }

    /// Downed again by a player, theirs; by a body no player has, nobody's.
    #[test]
    fn a_body_raised_and_downed_again_is_its_last_downers_kill() {
        for claimed in [true, false] {
            let mut app = told_field();
            let (_, me) = hunter(&mut app);
            let (link, other) = hunter(&mut app);
            let (foe, mate) = two_goblins(&mut app);
            floored_by(&mut app, me, foe);
            assert!(down(&app, foe));

            let far = app.world().get::<Position>(mate).unwrap().0;
            app.world_mut().get_mut::<Position>(mate).unwrap().0 = Vec2::ZERO;
            tick(&mut app, LIFTS_IN + 0.1);
            assert!(!down(&app, foe), "never lifted");
            app.world_mut().get_mut::<Position>(mate).unwrap().0 = far;

            match claimed {
                true => floored_by(&mut app, other, foe),
                false => floor(&mut app, foe),
            }
            assert!(down(&app, foe));
            tick(&mut app, BLEEDS_OUT * 1.1);
            assert_eq!(health(&app, foe), 0, "it never bled out");
            let whose: &[Entity] = if claimed { &[link] } else { &[] };
            assert_eq!(killers(&mut app), whose);
        }
    }

    #[test]
    fn a_body_a_minion_put_down_is_its_summoners_though_the_minion_is_gone() {
        let mut app = told_field();
        let (link, me) = hunter(&mut app);
        let minion = app.world_mut().spawn(crate::minions::Summoner(me)).id();
        let (foe, _) = two_goblins(&mut app);
        floored_by(&mut app, minion, foe);
        assert!(down(&app, foe));
        app.world_mut().despawn(minion);
        tick(&mut app, BLEEDS_OUT * 1.1);
        assert_eq!(killers(&mut app), [link]);
    }
}
