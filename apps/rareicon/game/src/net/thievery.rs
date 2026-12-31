//! Thievery's attempts to the server and its rulings back, and stealth asked
//! for and drawn. A game is opened from `net::interact`'s menu.

use crate::iso::Sprite;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{LiftPurse, PickLock, Sneak, Sneaking, Thieved};

use crate::GameSet;
use crate::actor::memao::{MemaoAnim, MemaoLayer, MemaoRig};
use crate::actor::player::Player;
use crate::input::{Action, Bindings, CanSneak};
use crate::ui::thievery::{Answer, Attempt};

pub struct NetThieveryPlugin;

impl Plugin for NetThieveryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CanSneak>()
            .add_systems(
                Update,
                (offer_sneak, send, sneak).chain().in_set(GameSet::Input),
            )
            .add_systems(Update, hear.in_set(GameSet::Simulate))
            .add_systems(Update, ghost.in_set(GameSet::Present));
    }
}

fn send(
    mut attempts: MessageReader<Attempt>,
    mut locks: Query<&mut MessageSender<PickLock>, With<Connected>>,
    mut purses: Query<&mut MessageSender<LiftPurse>, With<Connected>>,
) {
    for attempt in attempts.read() {
        match attempt.clone() {
            Attempt::Lock { lock, worked } => {
                if let Ok(mut sender) = locks.single_mut() {
                    sender.send::<GameChannel>(PickLock { lock, worked });
                }
            }
            Attempt::Purse { at } => {
                if let Ok(mut sender) = purses.single_mut() {
                    sender.send::<GameChannel>(LiftPurse { at });
                }
            }
        }
    }
}

fn hear(mut receivers: Query<&mut MessageReceiver<Thieved>>, mut answers: MessageWriter<Answer>) {
    for mut receiver in receivers.iter_mut() {
        for thieved in receiver.receive() {
            answers.write(Answer(thieved.0));
        }
    }
}

fn offer_sneak(
    sender: Query<(), (With<MessageSender<Sneak>>, With<Connected>)>,
    mut can: ResMut<CanSneak>,
) {
    can.set_if_neq(CanSneak(!sender.is_empty()));
}

/// Into stealth or out, asked of the server, which puts it on the body and
/// sends it back for every client to draw.
fn sneak(
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    player: Query<Has<Sneaking>, With<Player>>,
    mut sender: Query<&mut MessageSender<Sneak>, With<Connected>>,
) {
    if !bound.just_pressed(Action::Sneak, &keys) {
        return;
    }
    let (Ok(sneaking), Ok(mut sender)) = (player.single(), sender.single_mut()) else {
        return;
    };
    sender.send::<GameChannel>(Sneak(!sneaking));
}

/// How much of a body in stealth is drawn.
const GHOST: f32 = 0.45;

/// Every layer of a body in stealth drawn see-through, and back once it is
/// not. Only bodies in stealth, and those just out of it, are walked: a layer
/// is spawned opaque and nothing else touches its alpha.
fn ghost(
    sneaking: Query<&Children, (With<Sneaking>, With<MemaoAnim>)>,
    mut left: RemovedComponents<Sneaking>,
    bodies: Query<&Children, (Without<Sneaking>, With<MemaoAnim>)>,
    rigs: Query<&Children, With<MemaoRig>>,
    mut layers: Query<&mut Sprite, With<MemaoLayer>>,
) {
    let mut see = |children: &Children, alpha: f32| {
        for stack in children.iter().filter_map(|child| rigs.get(child).ok()) {
            for layer in stack {
                let Ok(mut sprite) = layers.get_mut(*layer) else {
                    continue;
                };
                if sprite.color.alpha() != alpha {
                    sprite.color.set_alpha(alpha);
                }
            }
        }
    };
    for children in &sneaking {
        see(children, GHOST);
    }
    for body in left.read() {
        if let Ok(children) = bodies.get(body) {
            see(children, 1.0);
        }
    }
}
