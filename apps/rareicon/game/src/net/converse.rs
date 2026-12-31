//! A conversation over the wire: where the server says it stands goes into the
//! panel, and what the player answers goes back. Only this client's; nobody
//! near is told.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Heard, Reply};

use crate::GameSet;
use crate::ui::converse::{Answer, Answered, Conversation, ConversePanelPlugin};
use crate::ui::interact::Menu;

pub struct NetConversePlugin;

impl Plugin for NetConversePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ConversePanelPlugin)
            .add_systems(Update, (hear, answer).chain().in_set(GameSet::Input));
    }
}

/// A conversation opening puts away the menu it was opened from.
fn hear(
    mut receivers: Query<&mut MessageReceiver<Heard>>,
    mut talk: ResMut<Conversation>,
    mut menu: ResMut<Menu>,
) {
    for mut receiver in &mut receivers {
        for heard in receiver.receive() {
            if heard.who.is_some() {
                talk.fill(heard.words);
            }
            talk.hear(heard.node, heard.offers, heard.who);
            if talk.is_open() {
                menu.shut();
            }
        }
    }
}

fn answer(
    mut answered: MessageReader<Answered>,
    mut sender: Query<&mut MessageSender<Reply>, With<Connected>>,
) {
    let Ok(mut sender) = sender.single_mut() else {
        answered.clear();
        return;
    };
    for answered in answered.read() {
        sender.send::<GameChannel>(match answered.0 {
            Answer::Take(slot) => Reply::Take(slot),
            Answer::GoOn => Reply::GoOn,
            Answer::Leave => Reply::Leave,
        });
    }
}
