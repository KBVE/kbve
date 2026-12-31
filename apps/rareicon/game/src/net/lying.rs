//! A stack put down out of the bag, and one lying picked up, asked of the
//! server: what lies where is its to say.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Companion, PickUp, PutDown};
use mmorpg_net::{GameChannel, PlayerId};

use crate::GameSet;
use crate::scenery::harvest::{Asked, Deed, Requested, What};
use crate::ui::drag::{LetGo, ToGround};
use crate::ui::inventory::Carried;

pub struct NetLyingPlugin;

impl Plugin for NetLyingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                put_down.after(LetGo).in_set(GameSet::Input),
                pick_up.after(Asked).in_set(GameSet::Simulate),
            ),
        );
    }
}

fn put_down(
    mut grounded: MessageReader<ToGround>,
    carried: Carried,
    bodies: Query<(Option<&PlayerId>, Option<&Companion>)>,
    mut senders: Query<&mut MessageSender<PutDown>, With<Connected>>,
) {
    let body = carried
        .who()
        .and_then(|who| bodies.get(who).ok())
        .and_then(|(id, companion)| super::pack::named(id, companion));
    let (Some(body), Ok(mut sender)) = (body, senders.single_mut()) else {
        grounded.clear();
        return;
    };
    for ground in grounded.read() {
        sender.send::<GameChannel>(PutDown {
            body,
            square: ground.square as u8,
            count: ground.count,
        });
    }
}

fn pick_up(
    mut asked: MessageReader<Requested>,
    mut senders: Query<&mut MessageSender<PickUp>, With<Connected>>,
) {
    for asked in asked.read() {
        let (What::Piece(piece), Deed::TakeUp) = (asked.found.what, asked.deed) else {
            continue;
        };
        if let (Some(id), Ok(mut sender)) = (piece.lying, senders.single_mut()) {
            sender.send::<GameChannel>(PickUp(id));
        }
    }
}
