//! What the game sounds like, all of it made by the game itself: nothing is
//! recorded. The `bank` is made as it starts, off the frame; `hear` sets
//! the beds (wind, sea, rain, engines) by how the world is, `cues` plays
//! what happens in it, and `mix` mixes them on the sound device's thread.
//!
//! Silent, the device never opened, whenever a switch runs the game for a
//! picture or a test rather than for someone at it ([`muted`]).

use bevy::prelude::*;

use crate::base::{Offload, Screen};

mod bank;
mod cues;
mod hear;
#[cfg(test)]
mod heard;
mod mix;
mod synth;

use bank::Bank;
use mix::{Desk, Room};

/// How loud the player has each part of it, nought to one, for the settings
/// to turn up and down.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub master: f32,
    pub world: f32,
    pub ship: f32,
    pub effects: f32,
    pub ui: f32,
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            master: 0.8,
            world: 1.0,
            ship: 1.0,
            effects: 1.0,
            ui: 1.0,
        }
    }
}

/// A slider's place as a gain: the ear takes halves of loudness, not of
/// height.
fn gain(slid: f32) -> f32 {
    slid.clamp(0.0, 1.0).powi(2)
}

/// Whether nothing is to be played: a shot, a film, a bench or a test.
pub fn muted() -> bool {
    use crate::base::dev::set;
    cfg!(test)
        || [
            "RENTEARTH_BACKGROUND",
            "RENTEARTH_BENCH",
            "RENTEARTH_MUSEUM_FLOW",
            "RENTEARTH_RECORD",
            "RENTEARTH_SHOT",
            "RENTEARTH_STILLS",
            "RENTEARTH_VIEW",
        ]
        .into_iter()
        .any(set)
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        use bevy::audio::{AddAudioSource, AudioPlugin};
        app.init_resource::<Volume>()
            .init_resource::<Desk>()
            .init_resource::<Making>()
            .add_plugins((hear::HearPlugin, cues::CuesPlugin))
            .add_systems(Update, made.run_if(resource_exists::<Making>))
            .add_systems(PostUpdate, room.after(hear::Listens));
        if !muted() {
            app.add_plugins(AudioPlugin::default())
                .add_audio_source::<Desk>()
                .add_systems(Startup, play);
        }
    }
}

#[derive(Resource)]
struct Making(Offload<Bank>);

impl FromWorld for Making {
    fn from_world(_: &mut World) -> Self {
        Self(Offload::started(Bank::make))
    }
}

fn made(mut commands: Commands, mut making: ResMut<Making>, desk: Res<Desk>) {
    if let Some(bank) = making.0.done() {
        desk.load(bank);
        commands.remove_resource::<Making>();
    }
}

fn play(mut commands: Commands, desk: Res<Desk>, mut desks: ResMut<Assets<Desk>>) {
    commands.spawn((
        Name::new("sound"),
        bevy::audio::AudioPlayer(desks.add(desk.clone())),
    ));
}

/// What all of it is heard through: the player's settings, and where the
/// ear is.
fn room(
    desk: Res<Desk>,
    volume: Res<Volume>,
    ear: Res<hear::Ear>,
    screen: Option<Res<State<Screen>>>,
    loading: Query<(), With<crate::places::city::Loading>>,
    mut was: Local<Option<Room>>,
) {
    let screen = screen.map_or(Screen::Playing, |screen| *screen.get());
    // Behind a screen it goes on, faint and far off; under the loading one,
    // and in the museum, there is nothing yet to hear.
    let (shown, behind) = match screen {
        Screen::Playing | Screen::Title if loading.is_empty() => (1.0, 17_000.0),
        Screen::Paused => (0.3, 900.0),
        _ => (0.0, 17_000.0),
    };
    let heard = room_of(&ear, &volume, shown, behind);
    if *was != Some(heard) {
        *was = Some(heard);
        desk.room(heard);
    }
}

/// A way between two pitches as the ear hears it.
fn pitched(from: f32, to: f32, by: f32) -> f32 {
    from * (to / from).powf(by.clamp(0.0, 1.0))
}

fn room_of(ear: &hear::Ear, volume: &Volume, shown: f32, behind: f32) -> Room {
    // Without air to carry it, only what comes through the hull is heard.
    let carried = ear.carried();
    let drowned = if ear.drowned { 480.0 } else { 17_000.0 };
    Room {
        world: gain(volume.world) * shown,
        ship: gain(volume.ship) * shown * (0.55 + 0.45 * carried),
        effects: gain(volume.effects) * shown * (0.4 + 0.6 * carried),
        ui: gain(volume.ui),
        master: gain(volume.master),
        outside: pitched(280.0, 17_000.0, carried).min(drowned).min(behind),
        hull: pitched(420.0, 17_000.0, carried).min(drowned).min(behind),
        echo: carried * (0.14 + 0.36 * ear.roofed + 0.1 * ear.streets),
        close: ear.roofed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_run_is_silent() {
        assert!(muted());
    }

    #[test]
    fn out_of_the_air_only_the_hull_carries_sound() {
        let volume = Volume::default();
        let heard = |air| {
            let ear = hear::Ear {
                air,
                ..hear::Ear::default()
            };
            room_of(&ear, &volume, 1.0, 17_000.0)
        };
        let (ground, space) = (heard(1.0), heard(0.0));
        assert!(space.outside < 300.0 && ground.outside > 16_000.0);
        assert!(space.hull < 450.0 && space.ship > space.effects);
        assert_eq!(space.echo, 0.0);
        assert_eq!(space.ui, ground.ui);
    }

    #[test]
    fn a_volume_slid_to_nought_is_silent() {
        assert_eq!(gain(0.0), 0.0);
        assert_eq!(gain(1.0), 1.0);
        let ear = hear::Ear::default();
        let off = Volume {
            effects: 0.0,
            ..Volume::default()
        };
        assert_eq!(room_of(&ear, &off, 1.0, 17_000.0).effects, 0.0);
    }
}
