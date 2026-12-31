//! A go at a station asked of the server, and its ruling back.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Craft, Crafted};

use crate::GameSet;
use crate::ui::craft::{Made, Make};

pub struct NetCraftPlugin;

impl Plugin for NetCraftPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, send.in_set(GameSet::Input))
            .add_systems(Update, hear.in_set(GameSet::Simulate));
    }
}

fn send(
    mut asked: MessageReader<Make>,
    mut senders: Query<&mut MessageSender<Craft>, With<Connected>>,
) {
    for make in asked.read() {
        if let Ok(mut sender) = senders.single_mut() {
            sender.send::<GameChannel>(Craft { action: make.0 });
        }
    }
}

fn hear(mut receivers: Query<&mut MessageReceiver<Crafted>>, mut made: MessageWriter<Made>) {
    for mut receiver in receivers.iter_mut() {
        for crafted in receiver.receive() {
            made.write(Made(crafted.0));
        }
    }
}
