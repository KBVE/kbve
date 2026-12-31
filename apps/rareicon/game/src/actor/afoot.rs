//! What a body somebody else is walking has to answer so that it is drawn the
//! same whoever that is: see `README.md`'s "Online and offline".

use bevy::prelude::*;

#[cfg(feature = "net")]
use crate::actor::combat::Swung;
use crate::actor::fauna::{Clip, Playing};
use crate::actor::memao::Facing;

/// What every creature has to answer so that it is drawn the same whoever is
/// walking it, its own behaviour alone or the server online.
pub trait Afoot: Component<Mutability = bevy::ecs::component::Mutable> {
    /// What the creature makes of the motion whoever is walking it produced.
    /// Only called online.
    fn afoot(&mut self, going: Vec2, delta: f32);

    /// What the creature does once it is dead, in place of [`Afoot::afoot`]:
    /// called by its own behaviour alone, and by [`follow_server`] online.
    fn slain(&mut self, playing: &mut Playing, delta: f32);

    /// The clip its current state plays, or `None` where the state is one a
    /// transition owns -- a shell shutting, a bite, a death -- and playing it
    /// from the state would restart what is already running.
    fn clip(&self) -> Option<Clip>;

    /// Which way it is turned, for [`follow_strikes`] to turn it from.
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "called by follow_strikes")
    )]
    fn facing(&self) -> Facing {
        Facing::Front
    }

    /// The server says it has just struck, turned `facing`: play the blow.
    /// Nothing by default, for a creature that does not fight.
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "called by follow_strikes")
    )]
    fn strike(&mut self, _facing: Facing, _playing: &mut Playing) {}

    /// Ends a blow [`Afoot::strike`] started once its clip has played out, so
    /// [`Afoot::afoot`] takes over again.
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "called by follow_strikes")
    )]
    fn settle(&mut self, _playing: &Playing) {}

    /// The server took health off it: flinch. Nothing by default, for a
    /// creature whose flinch the server already sends, or that has none.
    /// [`Afoot::settle`] ends it as it ends a blow.
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "called by follow_strikes")
    )]
    fn hurt(&mut self, _playing: &mut Playing) {}
}

/// The blows this client has already drawn on a body, so one is drawn once.
#[cfg(feature = "net")]
#[derive(Component)]
pub struct Drawn(u16);

/// Raises a [`Swung`] for every blow the server counts on any body, aimed
/// where the server says it was, for whichever rig the body wears to answer.
#[cfg(feature = "net")]
pub fn follow_swings(
    mut commands: Commands,
    mut swings: MessageWriter<Swung>,
    // Not our own body: this client swung it itself.
    mut counted: Query<
        (Entity, &mmorpg_net::dim2::Gnashed, Option<&mut Drawn>),
        (
            Changed<mmorpg_net::dim2::Gnashed>,
            Without<crate::actor::player::Player>,
        ),
    >,
) {
    for (who, gnashed, drawn) in counted.iter_mut() {
        match drawn {
            Some(mut drawn) if drawn.0 != gnashed.count => {
                drawn.0 = gnashed.count;
                swings.write(Swung {
                    who,
                    toward: gnashed.toward,
                });
            }
            Some(_) => {}
            // The count it arrived with is swings nobody here saw begin.
            // Tried: a body can arrive and leave view in one frame.
            None => {
                commands.entity(who).try_insert(Drawn(gnashed.count));
            }
        }
    }
}

/// Plays each blow the server counts, turned at what it struck, and each one
/// it lands on the creature, off [`Swung`] and
/// [`Struck`](crate::actor::vitals::Struck). `vitals::strike` raises none on
/// a body the server owns, so nothing doubles.
#[cfg(feature = "net")]
pub fn follow_strikes<C: Afoot>(
    mut swings: MessageReader<Swung>,
    mut blows: MessageReader<crate::actor::vitals::Struck>,
    mut creatures: Query<
        (Entity, &mut C, Option<&ChildOf>, &mut Playing),
        Without<crate::actor::vitals::Dead>,
    >,
) {
    let swings: Vec<Swung> = swings.read().copied().collect();
    let felt: Vec<Entity> = blows.read().map(|blow| blow.who).collect();
    for (art, mut creature, hung_from, mut playing) in creatures.iter_mut() {
        creature.settle(&playing);
        let body = hung_from.map(ChildOf::parent);
        let ours = |who: Entity| who == art || Some(who) == body;
        for swung in swings.iter().filter(|swung| ours(swung.who)) {
            let facing = Facing::along(swung.toward, creature.facing());
            creature.strike(facing, &mut playing);
        }
        // After the strike, as alone a blow landed interrupts the swing.
        if felt.iter().any(|who| ours(*who)) {
            creature.hurt(&mut playing);
        }
    }
}

/// Turns the motion the server sent into what the creature is doing. The art
/// hangs off a child of the replicated body, so the velocity is the parent's.
pub fn follow_server<C: Afoot>(
    time: Res<Time>,
    walking: Query<&crate::actor::player::Velocity>,
    mut creatures: Query<(
        &mut C,
        &ChildOf,
        Option<&mut Playing>,
        Has<crate::actor::vitals::Dead>,
    )>,
) {
    let delta = time.delta_secs();
    for (mut creature, hung_from, playing, dead) in creatures.iter_mut() {
        if let (true, Some(mut playing)) = (dead, playing) {
            creature.slain(&mut playing, delta);
            continue;
        }
        let Ok(velocity) = walking.get(hung_from.parent()) else {
            continue;
        };
        creature.afoot(velocity.0, delta);
    }
}

/// Plays whatever the creature's state says it should be playing, whoever is
/// walking it.
pub fn draw_state<C: Afoot>(mut creatures: Query<(&C, &mut Playing)>) {
    for (creature, mut playing) in creatures.iter_mut() {
        if let Some(clip) = creature.clip() {
            playing.play(clip);
        }
    }
}
