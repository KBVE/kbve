//! The server's word on a death, handed to `ui::slain` to say.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::Slain;

use crate::GameSet;
use crate::ui::slain::Felled;

pub struct NetSlainPlugin;

impl Plugin for NetSlainPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, hear.in_set(GameSet::Simulate));
    }
}

fn hear(mut receivers: Query<&mut MessageReceiver<Slain>>, mut felled: MessageWriter<Felled>) {
    for mut receiver in receivers.iter_mut() {
        for Slain { by, dropped, worn } in receiver.receive() {
            felled.write(Felled { by, dropped, worn });
        }
    }
}
