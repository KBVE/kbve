//! A warden at every town gate by night, who answers a hail aloud: a body
//! standing just inside the portcullis from nightfall to dawn, drawn as the
//! realm's scouts are, its answer a [`Saying`] everybody by the gate hears.
//!
//! What it answers is `rareicon_world::great_doors::GreatDoor::answer`;
//! `estate::swing` asks it and puts the line on the warden.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Position, Saying, Storey, Velocity, Wearing};
use mmorpg_net::{NpcId, Outfit, PlayerId, PlayerName};
use rareicon_world::great_doors::{Answer, doors};
use rareicon_world::items::Wardrobe;

use crate::hours::Hours;
use crate::sight::{Parish, Standing, cell_of};

/// The warden of great door `0`, by its index.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Warden(pub u16);

/// When the line on a warden was called, by the server's clock.
#[derive(Component)]
struct CalledAt(f32);

/// The row a warden is drawn and dressed as: the realm's scout.
const WARDEN_ROW: &str = "goblin-scout";

/// Seconds a warden's answer stays said.
const SAID_FOR: f32 = 5.0;

pub struct WardenPlugin;

impl Plugin for WardenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (post, fall_quiet));
    }
}

/// A warden at every portcullis from nightfall, gone at dawn: only once a
/// player is here to be sent one, as a squad is raised.
fn post(
    mut commands: Commands,
    hours: Res<Hours>,
    players: Query<(), With<PlayerId>>,
    wardens: Query<(Entity, &Warden)>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    if !hours.0.is_night() {
        for (body, _) in &wardens {
            commands.entity(body).despawn();
        }
        return;
    }
    if players.is_empty() {
        return;
    }
    let npc = rareicon_world::sheet::NpcId::of(WARDEN_ROW);
    for (at, door) in doors().iter().enumerate() {
        let at = at as u16;
        let Some(stand) = door.warden_stand() else {
            continue;
        };
        if wardens.iter().any(|(_, warden)| warden.0 == at) {
            continue;
        }
        let cell = cell_of(stand);
        let room = parish.room(cell, &mut allocator);
        commands.spawn((
            Warden(at),
            NpcId(npc.0),
            PlayerName("Gate Warden".to_string()),
            Outfit((u32::from(at) % crate::squads::LOOKS) as u8),
            Wearing(Wardrobe::of(rareicon_world::items::worn_by(npc))),
            Position(stand),
            (Velocity(Vec2::ZERO), Storey::GROUND),
            Replicate::to_clients(NetworkTarget::All),
            Standing(cell),
            Rooms::single(room),
            InterpolationTarget::to_clients(NetworkTarget::All),
        ));
    }
}

/// `answer` called by the warden of door `door`, if it has one up.
pub(crate) fn call(
    commands: &mut Commands,
    wardens: &Query<(Entity, &Warden)>,
    door: u16,
    answer: Answer,
    now: f32,
) {
    if let Some((body, _)) = wardens.iter().find(|(_, warden)| warden.0 == door) {
        commands
            .entity(body)
            .insert((Saying::from(answer.said()), CalledAt(now)));
    }
}

fn fall_quiet(mut commands: Commands, time: Res<Time>, called: Query<(Entity, &CalledAt)>) {
    for (body, at) in &called {
        if time.elapsed_secs() - at.0 >= SAID_FOR {
            commands.entity(body).remove::<(Saying, CalledAt)>();
        }
    }
}
