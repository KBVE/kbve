//! Party members who run out of health go down rather than die. A downed body
//! dies if hit again, if the whole party is down, or after
//! [`rareicon_world::downed::BLEEDS_OUT`]. The rule and its numbers are
//! `rareicon_world::downed`'s, which the server runs too.

use bevy::prelude::*;

use crate::GameSet;
use crate::actor::party::PartyMember;
use crate::actor::player::Velocity;
use crate::actor::vitals::{Died, Health};

pub use rareicon_world::downed::{Downed, LIFT_REACH as REACH, Lifting, goes_down};

pub struct DownedPlugin;

impl Plugin for DownedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            // After blows resolve, and before anything draws a figure. Online
            // the server counts the clock and lifts the body, and the
            // replicated `Downed` is what is drawn.
            (bleed_out, pick_up, the_last_one_down)
                .chain()
                .after(crate::actor::vitals::strike)
                .in_set(GameSet::Simulate)
                .run_if(not(resource_exists::<crate::net::Online>)),
        )
        .add_systems(Update, lie_still.in_set(GameSet::Input))
        .add_observer(forget_the_lift);
    }
}

/// A lift is the one standing over the body's, and goes when the body is up
/// or gone, so the next fall starts it from nought.
fn forget_the_lift(up: On<Remove<Downed>>, mut commands: Commands) {
    if let Ok(mut body) = commands.get_entity(up.entity) {
        body.remove::<Lifting>();
    }
}

/// In `Input` so it overrules whatever `read_input` or `march` asked for
/// before `apply_velocity` runs in `Movement`.
fn lie_still(
    mut fallen: Query<&mut Velocity, Or<(With<Downed>, With<crate::actor::vitals::Dead>)>>,
) {
    for mut velocity in &mut fallen {
        // Guarded to avoid tripping change detection every frame.
        if velocity.0 != Vec2::ZERO {
            velocity.0 = Vec2::ZERO;
        }
    }
}

/// The world's clock, or its epoch where a test keeps none.
fn now_of(clock: Option<&crate::world::clock::Clock>) -> rareicon_world::WorldTime {
    clock.map_or_else(Default::default, |clock| clock.0)
}

fn bleed_out(
    clock: Option<Res<crate::world::clock::Clock>>,
    mut commands: Commands,
    mut deaths: MessageWriter<Died>,
    down: Query<(Entity, &Downed, &Health)>,
) {
    let now = now_of(clock.as_deref());
    for (who, downed, health) in &down {
        if !downed.bled_out(now) {
            continue;
        }
        commands.entity(who).remove::<Downed>();
        commands.entity(who).insert(crate::actor::vitals::Dead);
        deaths.write(Died {
            who,
            from: None,
            was: health.most(),
        });
    }
}

fn pick_up(
    time: Res<Time>,
    mut commands: Commands,
    helpers: Query<
        &Transform,
        (
            With<crate::actor::party::Ours>,
            Without<Downed>,
            Without<crate::actor::vitals::Dead>,
        ),
    >,
    mut down: Query<(Entity, &Transform, Option<&mut Lifting>, &mut Health), With<Downed>>,
) {
    for (who, at, lifting, mut health) in &mut down {
        let here = at.translation.truncate();
        // Any helper in reach; extra helpers do not lift faster.
        let reached = helpers
            .iter()
            .any(|helper| helper.translation.truncate().distance(here) <= REACH);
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
        let helped = Downed::helped_up(health.most());
        health.restore(helped);
        commands.entity(who).remove::<Downed>();
    }
}

fn the_last_one_down(
    mut commands: Commands,
    mut deaths: MessageWriter<Died>,
    party: Query<
        (Entity, Option<&Downed>, &Health),
        (With<PartyMember>, Without<crate::actor::vitals::Dead>),
    >,
) {
    if party.is_empty() || party.iter().any(|(_, downed, _)| downed.is_none()) {
        return;
    }
    for (who, _, health) in &party {
        commands.entity(who).remove::<Downed>();
        commands.entity(who).insert(crate::actor::vitals::Dead);
        deaths.write(Died {
            who,
            from: None,
            was: health.most(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::actor::vitals::{Hurt, strike};

    fn field() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Hurt>()
            .add_message::<crate::actor::vitals::Struck>()
            .add_message::<Died>()
            .add_systems(Update, strike);
        app
    }

    fn ally(app: &mut App, most: u32, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                PartyMember,
                crate::actor::party::Ours,
                Health::new(most),
                Velocity::default(),
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id()
    }

    fn hit(app: &mut App, who: Entity, amount: u32) {
        app.world_mut().write_message(Hurt {
            target: who,
            amount,
            from: None,
            guarded: false,
            soaked: true,
        });
        app.update();
    }

    fn is_down(app: &App, who: Entity) -> bool {
        app.world().entity(who).contains::<Downed>()
    }

    fn is_dead(app: &App, who: Entity) -> bool {
        app.world()
            .entity(who)
            .contains::<crate::actor::vitals::Dead>()
    }

    #[test]
    fn running_out_puts_an_ally_on_the_ground_rather_than_under_it() {
        let mut app = field();
        let who = ally(&mut app, 10, Vec2::ZERO);
        hit(&mut app, who, 50 * crate::actor::stats::SCALE);

        assert!(is_down(&app, who), "they died outright");
        assert!(!is_dead(&app, who));
        assert_eq!(
            app.world().get::<Health>(who).unwrap().now(),
            crate::actor::stats::SCALE,
            "a body on the ground is at one point, not nothing"
        );
    }

    #[test]
    fn a_blow_on_a_body_already_down_finishes_it() {
        let mut app = field();
        let who = ally(&mut app, 10, Vec2::ZERO);
        hit(&mut app, who, 50 * crate::actor::stats::SCALE);
        assert!(is_down(&app, who));

        hit(&mut app, who, crate::actor::stats::SCALE);
        assert!(is_dead(&app, who), "it got up off a second blow");
        assert!(!is_down(&app, who), "dead and down at once");
    }

    #[test]
    fn anything_not_on_our_side_simply_dies() {
        let mut app = field();
        let slime = app.world_mut().spawn(Health::new(4)).id();
        hit(&mut app, slime, 9);

        assert!(is_dead(&app, slime));
        assert!(!is_down(&app, slime));
    }

    #[test]
    fn the_last_one_down_takes_the_party_with_them() {
        let mut app = field();
        app.add_systems(Update, the_last_one_down.after(strike));
        let first = ally(&mut app, 10, Vec2::ZERO);
        let second = ally(&mut app, 10, Vec2::new(200.0, 0.0));

        hit(&mut app, first, 50);
        app.update();
        assert!(!is_dead(&app, first), "one down is not a wipe");

        hit(&mut app, second, 50);
        app.update();
        for who in [first, second] {
            assert!(is_dead(&app, who), "somebody is still waiting for a rescue");
        }
    }

    #[test]
    fn a_party_that_is_all_standing_is_left_alone() {
        // `is_empty` and "all are down" are one line apart; the wrong one kills
        // everybody the moment the world starts.
        let mut app = field();
        app.add_systems(Update, the_last_one_down.after(strike));
        let who = ally(&mut app, 10, Vec2::ZERO);
        app.update();
        assert!(!is_dead(&app, who), "a healthy party died of nothing");
    }

    #[test]
    fn a_body_that_goes_over_mid_stride_does_not_slide_on() {
        // Regression: a companion kept walking after going down, on the
        // velocity it had when it fell.
        let mut app = field();
        app.add_systems(Update, lie_still);
        let who = ally(&mut app, 10, Vec2::ZERO);
        app.world_mut()
            .entity_mut(who)
            .insert(Velocity(Vec2::new(40.0, 0.0)));
        hit(&mut app, who, 10);
        app.update();

        assert!(is_down(&app, who), "the blow should have put it down");
        assert_eq!(
            app.world().entity(who).get::<Velocity>().unwrap().0,
            Vec2::ZERO,
            "a body on the ground walks nowhere"
        );
    }

    /// Online the server bleeds the body out, lifts it and ends the party,
    /// and the replicated `Downed` is only drawn here; a clock run on this end
    /// too would kill a body the server still has on the ground.
    #[test]
    fn online_the_clock_is_the_servers() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(crate::net::Online)
            .add_message::<Died>()
            .add_plugins(DownedPlugin);
        let who = ally(&mut app, 10, Vec2::ZERO);
        app.world_mut()
            .entity_mut(who)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(
                rareicon_world::downed::BLEEDS_OUT + 1.0,
            ));
        app.update();
        assert!(is_down(&app, who), "the drawn body got up or went over");
        assert!(!is_dead(&app, who), "it died on this end alone");
    }

    #[test]
    fn the_dead_do_not_march() {
        let mut app = field();
        app.add_systems(Update, lie_still);
        let who = ally(&mut app, 10, Vec2::ZERO);
        app.world_mut()
            .entity_mut(who)
            .insert((crate::actor::vitals::Dead, Velocity(Vec2::new(0.0, 40.0))));
        app.update();

        assert_eq!(
            app.world().entity(who).get::<Velocity>().unwrap().0,
            Vec2::ZERO,
            "a corpse keeping formation is a corpse being carried by the party"
        );
    }
}
