//! Who comes for whom. A body in a band goes down rather than dying, its
//! band-mates lift it, and a band with nobody left standing goes over
//! together; see `downed`. A player's party is a band -- the player, their
//! companions and their minions -- and so is a town's squad and a warship's
//! stick of troopers.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Companion, Minion};

/// The band a body stands with, by the band's entity.
#[derive(Component, Debug, PartialEq, Eq)]
#[relationship(relationship_target = Band)]
pub struct InBand(pub Entity);

/// A band's bodies.
#[derive(Component, Debug, Default, PartialEq, Eq)]
#[relationship_target(relationship = InBand)]
pub struct Band(Vec<Entity>);

/// A player's party, kept apart from the player's body so a companion's band
/// is not its owner's health: one entity a player, for as long as the world
/// runs.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Party(pub PlayerId);

#[derive(Resource, Default)]
struct Parties(HashMap<u64, Entity>);

pub struct BandPlugin;

impl Plugin for BandPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Parties>()
            .add_observer(a_player_heads_their_party)
            .add_observer(a_companion_follows_its_owner)
            .add_observer(a_minion_serves_its_owner);
    }
}

fn party(commands: &mut Commands, parties: &mut Parties, owner: PlayerId) -> Entity {
    *parties
        .0
        .entry(owner.0)
        .or_insert_with(|| commands.spawn(Party(owner)).id())
}

fn join(commands: &mut Commands, parties: &mut Parties, who: Entity, owner: PlayerId) {
    let band = party(commands, parties, owner);
    commands.entity(who).insert(InBand(band));
}

fn a_player_heads_their_party(
    added: On<Add<PlayerId>>,
    ids: Query<&PlayerId>,
    mut parties: ResMut<Parties>,
    mut commands: Commands,
) {
    if let Ok(id) = ids.get(added.entity) {
        join(&mut commands, &mut parties, added.entity, *id);
    }
}

fn a_companion_follows_its_owner(
    added: On<Add<Companion>>,
    companions: Query<&Companion>,
    mut parties: ResMut<Parties>,
    mut commands: Commands,
) {
    if let Ok(companion) = companions.get(added.entity) {
        join(&mut commands, &mut parties, added.entity, companion.owner);
    }
}

fn a_minion_serves_its_owner(
    added: On<Add<Minion>>,
    minions: Query<&Minion>,
    mut parties: ResMut<Parties>,
    mut commands: Commands,
) {
    if let Ok(minion) = minions.get(added.entity) {
        join(&mut commands, &mut parties, added.entity, minion.owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_their_companions_and_minions_are_one_band() {
        let mut app = App::new();
        app.add_plugins(BandPlugin);
        let player = app.world_mut().spawn(PlayerId(3)).id();
        let companion = app
            .world_mut()
            .spawn(Companion {
                owner: PlayerId(3),
                slot: 0,
            })
            .id();
        let stranger = app.world_mut().spawn(PlayerId(4)).id();
        app.update();
        let band = |who| app.world().get::<InBand>(who).map(|band| band.0);
        assert!(band(player).is_some());
        assert_eq!(band(player), band(companion));
        assert_ne!(band(player), band(stranger));
    }
}
