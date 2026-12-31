//! The airships' goblins: each ship's crew riding its deck, and each dock
//! tower's keepers at its berths.
//!
//! Who they are and where the hour has them is `rareicon_world::crew`; this
//! puts a body under each and keeps it there. Nothing walks them: a ship's
//! hands are carried with the ship as a point of its deck is, and a tower's
//! stand their post.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Position, Velocity, Wearing};
use mmorpg_net::{Health, NpcId, Outfit, PlayerId, PlayerName};
use rareicon_world::crew::{Hand, Post, hands};
use rareicon_world::items::Wardrobe;

use crate::hours::Hours;
use crate::session::Home;
use crate::sight::{Parish, Standing, cell_of};
use crate::vitals::whole;

/// Which hand a body is.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Crewing(pub Hand);

/// Present once the crews are raised.
#[derive(Resource)]
struct Raised;

pub struct CrewPlugin;

impl Plugin for CrewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            raise.run_if(
                not(resource_exists::<Raised>).and_then(|| rareicon_world::warm::ROUTES.done()),
            ),
        )
        .add_systems(FixedUpdate, keep);
    }
}

/// A look of its own off where it works, so two hands are two faces.
fn outfit_of(hand: &Hand) -> u8 {
    let (post, at) = match hand.post {
        Post::Ship(ship) => (i32::from(ship.route), i32::from(ship.nth)),
        Post::Tower(dock) => (-1 - dock as i32, 0),
    };
    let seed = IVec2::new(post, at * 8 + i32::from(hand.nth) + 7717);
    (rareicon_world::noise::hash(seed) % crate::squads::LOOKS) as u8
}

/// Every hand at its post, the first time anybody is here to see them, for
/// the reason `squads::raise` waits.
fn raise(
    mut commands: Commands,
    hours: Res<Hours>,
    players: Query<(), With<PlayerId>>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    if players.is_empty() {
        return;
    }
    for hand in hands() {
        let post = hand.goal(hours.0);
        let cell = cell_of(post.at);
        let room = parish.room(cell, &mut allocator);
        commands.spawn((
            NpcId(hand.npc.0),
            PlayerName(hand.name.to_string()),
            Outfit(outfit_of(&hand)),
            (Health::full(whole(hand.npc)), Home(post.at)),
            Wearing(Wardrobe::of(hand.kit())),
            Position(post.at),
            (Velocity(Vec2::ZERO), post.storey),
            Replicate::to_clients(NetworkTarget::All),
            Standing(cell),
            Rooms::single(room),
            InterpolationTarget::to_clients(NetworkTarget::All),
            Crewing(hand),
        ));
    }
    commands.insert_resource(Raised);
}

/// Each hand where the hour has it: a ship's carried with its deck, fallen or
/// not, since a body lying on the planks goes where they go.
fn keep(hours: Res<Hours>, mut crew: Query<(&Crewing, &mut Position)>) {
    for (crewing, mut at) in &mut crew {
        let goal = crewing.0.goal(hours.0).at;
        if at.0 != goal {
            at.0 = goal;
        }
    }
}
