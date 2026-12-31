//! A gate shut for the night hailed of its warden on the server, who calls
//! the answer back over the gate as a line anybody near hears.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::Hail;

use crate::GameSet;
use crate::scenery::harvest::{Asked, Deed, Requested, What};

pub struct NetGatePlugin;

impl Plugin for NetGatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, hail.after(Asked).in_set(GameSet::Simulate));
    }
}

fn hail(
    mut asked: MessageReader<Requested>,
    mut senders: Query<&mut MessageSender<Hail>, With<Connected>>,
) {
    for asked in asked.read() {
        let (What::Hail(hailing), Deed::Hail) = (asked.found.what, asked.deed) else {
            continue;
        };
        if let Ok(mut sender) = senders.single_mut() {
            sender.send::<GameChannel>(Hail { door: hailing.door });
        }
    }
}
