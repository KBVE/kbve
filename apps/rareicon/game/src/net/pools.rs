//! Keeping the local pools honest about what the server says.
//!
//! Energy is spent by `mmorpg_net::dim2::walk` and `swing`, which both ends
//! run, so online the number that counts arrives over the wire. The game draws from
//! `vitals::Energy` -- the bar in the corner, the gait, the swing -- and this
//! is the one place the server's copy becomes that one.
//!
//! The same shape `bodies::follow_health` uses for health, and kept apart from
//! it for the same reason `strike` is its own module: what a body looks like
//! and what it has left are two jobs.
//!
//! # Why a breath is added here
//!
//! [`Breath`] is how long since a body last ran, which `walk` waits on before
//! any energy comes back, and it is not replicated -- both ends count the same
//! strides. So the predicted body needs one of its own or the client's
//! prediction never gets its wind back and every rest is a correction.
//!
//! Rage the same way: the server fills it from blows and `swing` spends it, so
//! online the bar the rage key reads is the server's. And mana: the server
//! spends it on every cast it lets go off, and refills it.

use bevy::prelude::*;
use mmorpg_net::Energy as Sent;
use mmorpg_net::Mana as SentMana;
use mmorpg_net::Rage as SentRage;
use mmorpg_net::dim2::{Breath, Cadence};

use crate::GameSet;
use crate::actor::vitals::{Energy, Mana, Mirrored, Rage};

pub struct PoolsPlugin;

impl Plugin for PoolsPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(carry_breath)
            // Before `Present`, so the bar is drawn from the server's number
            // on the frame it arrives. Safe now that `Mirrored` keeps the
            // offline rules off the pool in `Simulate` and before it.
            .add_systems(
                Update,
                (follow_energy, follow_rage, follow_mana)
                    .after(GameSet::Simulate)
                    .before(GameSet::Present),
            );
    }
}

/// Gives a body somewhere to keep the time since it last ran and since its
/// last swing, and marks its pool as the server's.
///
/// On every body that arrives with a pool, not only our own: the server walks
/// them all, and a body this client is merely watching still has its energy
/// replicated to it.
fn carry_breath(trigger: On<Add<Sent>>, mut commands: Commands) {
    commands
        .entity(trigger.entity)
        .insert((Breath::default(), Cadence::default(), Mirrored));
}

/// Copies what the server says a body has left into what the game spends.
///
/// Written only on a difference, so a body standing at full is not reported as
/// changed every frame -- `vitals` has systems watching its pools.
fn follow_energy(mut bodies: Query<(&Sent, &mut Energy)>) {
    for (sent, mut energy) in bodies.iter_mut() {
        let pool = crate::net::bodies::from_wire(sent.current, sent.max);
        if energy.now() != pool.now() || energy.most() != pool.most() {
            energy.0 = pool;
        }
    }
}

/// [`follow_energy`] for rage.
fn follow_rage(mut bodies: Query<(&SentRage, &mut Rage)>) {
    for (sent, mut rage) in bodies.iter_mut() {
        let pool = crate::net::bodies::from_wire(sent.current, sent.max);
        if rage.now() != pool.now() || rage.most() != pool.most() {
            rage.0 = pool;
        }
    }
}

/// [`follow_energy`] for mana.
fn follow_mana(mut bodies: Query<(&SentMana, &mut Mana)>) {
    for (sent, mut mana) in bodies.iter_mut() {
        let pool = crate::net::bodies::from_wire(sent.current, sent.max);
        if mana.now() != pool.now() || mana.most() != pool.most() {
            mana.0 = pool;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wire and the pool count the same tenths, so a full bar online is a
    /// full bar offline.
    #[test]
    fn the_wire_and_the_game_agree_on_a_full_pool() {
        let mut app = App::new();
        app.add_systems(Update, follow_energy);
        let who = app
            .world_mut()
            .spawn((Sent::full(1200), Energy::new(1200)))
            .id();
        app.update();
        let pool = app.world().get::<Energy>(who).unwrap();
        assert_eq!(pool.now(), 1200);
        assert_eq!(pool.most(), 1200);
    }

    #[test]
    fn a_body_with_a_server_pool_is_kept_from_the_offline_rules() {
        let mut app = App::new();
        app.add_observer(carry_breath);
        let who = app.world_mut().spawn(Sent::full(120)).id();
        app.world_mut().flush();
        assert!(app.world().get::<Mirrored>(who).is_some());
        assert!(app.world().get::<Cadence>(who).is_some());
    }

    /// And a spend on the server is a spend in the corner.
    #[test]
    fn what_the_server_spent_is_what_the_bar_shows() {
        let mut app = App::new();
        app.add_systems(Update, follow_energy);
        let who = app
            .world_mut()
            .spawn((Sent::full(1200), Energy::new(1200)))
            .id();
        app.world_mut().get_mut::<Sent>(who).unwrap().spend(300);
        app.update();
        assert_eq!(app.world().get::<Energy>(who).unwrap().now(), 900);

        // Including back up again: the server is the only thing that decides
        // either direction once there is a server.
        app.world_mut().get_mut::<Sent>(who).unwrap().restore(300);
        app.update();
        assert_eq!(app.world().get::<Energy>(who).unwrap().now(), 1200);
    }

    /// The rule the client predicts with is the rule the server decides with,
    /// so the numbers behind it have to be one set.
    #[test]
    fn the_offline_numbers_and_the_wires_agree() {
        assert_eq!(
            mmorpg_net::dim2::SPRINT_COST,
            crate::actor::vitals::SPRINT_COST
        );
        assert_eq!(
            u32::from(mmorpg_net::dim2::SPRINT_FLOOR),
            crate::actor::vitals::SPRINT_FLOOR
        );
        assert_eq!(
            u32::from(mmorpg_net::dim2::SWING_COST),
            crate::actor::combat::SWING_COST
        );
        assert_eq!(
            u32::from(mmorpg_net::dim2::AXE_COST),
            crate::scenery::chop::AXE_COST
        );
    }
}
