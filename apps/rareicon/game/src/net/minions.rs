//! Asking for a minion, and drawing the ones that come back with the art the
//! offline one uses. A dressed minion carries `actor::minion::Minion`, which
//! picks its clip, sheet and shadow, but none of the systems that move it run
//! online.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Minion as Sent, Position, SummonRequest};

use crate::GameSet;
use crate::actor::minion::{Minion, Minions, outfit};
use crate::actor::shadow::{ShadowArt, ShadowMaterial};
use crate::actor::spell::MinionsFull;
use crate::actor::summoning;
use crate::net::bodies::Dressed;
use crate::net::connect::Me;

/// What a replicated minion hits for.
///
/// The client's own number comes off the spell that raised it, and a viewer
/// has neither the spell nor any use for the answer: nothing this end does
/// with a minion reads it, because the server is what swings. Kept rather than
/// dropped so the component is whole.
const HITS_FOR: u32 = 0;

pub struct NetMinionPlugin;

impl Plugin for NetMinionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MinionsFull>()
            .add_systems(Update, count.before(GameSet::Simulate))
            .add_systems(Update, (ask, dress, follow).in_set(GameSet::Simulate))
            .add_systems(
                Update,
                crate::actor::afoot::follow_strikes::<Minion>.in_set(GameSet::Movement),
            );
    }
}

/// One left out of sight is not counted here: the server refuses that summon,
/// and `net::spells` hears it.
fn count(me: Option<Res<Me>>, minions: Query<&Sent>, mut full: ResMut<MinionsFull>) {
    let ours = me.map_or(0, |me| {
        minions
            .iter()
            .filter(|minion| minion.owner.0 == me.0.player_id)
            .count()
    });
    full.set_if_neq(MinionsFull(ours >= rareicon_world::spells::MINIONS_AT_ONCE));
}

fn follow(mut minions: Query<(&Sent, &mut Minion)>) {
    for (sent, mut minion) in minions.iter_mut() {
        if sent.risen && !minion.risen() {
            minion.rise_now();
        }
    }
}

/// Turns a finished cast into a request.
///
/// Off `summoning::Opened` for the same reason the offline one is: a cast that
/// was refused never opens, so nothing here has to know what a spell costs.
fn ask(
    mut opened: MessageReader<summoning::Opened>,
    // Somebody else's ritual plays out here too, and is theirs to ask for.
    ours: Query<(), With<crate::actor::player::Player>>,
    mut sender: Query<&mut MessageSender<SummonRequest>, With<Connected>>,
) {
    // Read to the end whether or not a server is listening, or the next frame
    // asks for a minion the player summoned a moment ago.
    let asked: Vec<Vec2> = opened
        .read()
        .filter(|cast| cast.spell.summons() && ours.contains(cast.who))
        .map(|cast| cast.at)
        .collect();

    let Ok(mut sender) = sender.single_mut() else {
        return;
    };
    for at in asked {
        sender.send::<GameChannel>(SummonRequest { at });
    }
}

/// Puts the art on a minion the server raised.
fn dress(
    mut commands: Commands,
    minions: Option<Res<Minions>>,
    art: Option<Res<ShadowArt>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
    arriving: Query<(Entity, &Sent, &Position), Without<Dressed>>,
) {
    // The sheets are stitched a frame or two after startup; until they are
    // there is nothing to dress with and the minion waits.
    let Some(minions) = minions else {
        return;
    };

    for (entity, sent, at) in arriving.iter() {
        outfit(
            &mut commands,
            entity,
            &minions,
            art.as_deref(),
            &mut inks,
            // Its owner's body, which this client may not have: a minion is
            // drawn the same either way, and nothing online reads it.
            entity,
            sent.ground,
            at.0,
            rareicon_world::spells::Spell::SummonMinion.seconds(),
            HITS_FOR,
        );
        commands
            .entity(entity)
            .insert((Dressed, crate::actor::player::Velocity::default()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the summoning is sent. Asking for every cast would raise a minion
    /// out of a heal.
    #[test]
    fn nothing_but_a_summoning_is_asked_for() {
        use crate::actor::spell::SPELLS;

        let summoning: Vec<_> = SPELLS.into_iter().filter(|spell| spell.summons()).collect();
        assert_eq!(summoning, vec![crate::actor::spell::Spell::SummonMinion]);
    }

    #[test]
    fn only_a_minion_of_ours_fills_the_party() {
        let mut app = App::new();
        app.init_resource::<MinionsFull>()
            .insert_resource(Me(mmorpg_net::JoinAccepted {
                player_id: 7,
                name: "guest".into(),
                guest: true,
            }))
            .add_systems(Update, count);
        let raise = |app: &mut App, owner| {
            app.world_mut()
                .spawn(Sent {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: mmorpg_net::PlayerId(owner),
                    risen: true,
                })
                .id()
        };
        let full = |app: &mut App| {
            app.update();
            app.world().resource::<MinionsFull>().0
        };
        raise(&mut app, 8);
        assert!(!full(&mut app), "somebody else's was counted");
        let ours = raise(&mut app, 7);
        assert!(full(&mut app), "ours was not counted");
        app.world_mut().despawn(ours);
        assert!(!full(&mut app), "it still counts once it is gone");
    }
}
