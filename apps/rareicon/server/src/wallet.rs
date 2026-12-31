//! Each player's purse: copper on the body they drive, given to it as it
//! joins, and told to its own client alone whenever it changes. A shop's
//! till and a household's coins are `purse`'s, kept apart.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Companion, Pursed};
use mmorpg_net::{GameChannel, PlayerId};
use rareicon_world::money::Purse;

pub struct WalletPlugin;

impl Plugin for WalletPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(given).add_systems(Update, tell);
    }
}

/// A player's own body given an empty purse; a companion's spends theirs.
fn given(
    body: On<Add<PlayerId>>,
    bodies: Query<(), (Without<Companion>, Without<Purse>)>,
    mut commands: Commands,
) {
    if bodies.contains(body.entity) {
        commands.entity(body.entity).insert(Purse::default());
    }
}

/// Each purse changed told to the client of the player whose it is.
fn tell(
    purses: Query<(&ControlledBy, &Purse), Changed<Purse>>,
    mut senders: Query<&mut MessageSender<Pursed>>,
) {
    for (owner, purse) in &purses {
        if let Ok(mut sender) = senders.get_mut(owner.owner) {
            sender.send::<GameChannel>(Pursed(purse.0));
        }
    }
}
