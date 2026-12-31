//! What the server says a gathering paid, handed to `scenery::spoils` as the
//! same [`Paid`] the tables raise offline.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::Gathered;

use crate::GameSet;
use crate::scenery::spoils::Paid;

pub struct PayPlugin;

impl Plugin for PayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, hear_gathered.in_set(GameSet::Simulate));
    }
}

fn hear_gathered(
    mut receivers: Query<&mut MessageReceiver<Gathered>>,
    mut paid: MessageWriter<Paid>,
) {
    for mut receiver in receivers.iter_mut() {
        for gathered in receiver.receive() {
            paid.write(Paid {
                skill: gathered.skill,
                xp: gathered.xp,
                items: gathered.items,
                at: gathered.at,
                total: Some(gathered.total),
            });
        }
    }
}
