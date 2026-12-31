//! A storm's lightning: when it strikes is told by the clock alone, so it is
//! the same wherever it is asked; for the moment it lasts a light stands
//! over everything, from the way it struck.

use bevy::prelude::*;

use super::falling::Falling;
use crate::world::sky::{Day, Roofed};

pub struct LightningPlugin;

impl Plugin for LightningPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Flash>()
            .add_systems(Startup, spawn)
            .add_systems(Update, strike);
    }
}

/// The lightning now: how bright it stands on open ground in lux, and the
/// way to where it struck.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Flash {
    pub lux: f32,
    pub toward: Vec3,
}

impl Default for Flash {
    fn default() -> Self {
        Self {
            lux: 0.0,
            toward: Vec3::Y,
        }
    }
}

#[derive(Component)]
struct Bolt;

const COLOUR: Color = Color::srgb(0.78, 0.84, 1.0);
/// Seconds in which lightning strikes once.
pub const SLOT: f32 = 6.5;
/// Lux at its brightest, to an eye set for the day.
const LUX: f32 = 400_000.0;
/// Its strokes: seconds after the first, and how bright each is of it.
const STROKES: [(f32, f32); 4] = [(0.0, 0.7), (0.09, 1.0), (0.16, 0.45), (0.34, 0.6)];
/// Seconds a stroke takes to fade by two thirds.
const FADES: f32 = 0.055;

fn chance(slot: u32, salt: u32) -> f32 {
    let mut h = slot.wrapping_mul(0x9e37_79b1) ^ salt.wrapping_mul(0x85eb_ca77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// A slot's stroke: the second it strikes, how near it is, nought to one,
/// and the way to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub at: f32,
    pub near: f32,
    pub toward: Vec3,
}

pub fn strike_in(n: u32) -> Strike {
    let turn = chance(n, 3) * std::f32::consts::TAU;
    let up = 0.5 + 0.8 * chance(n, 4);
    Strike {
        at: n as f32 * SLOT + chance(n, 1) * (SLOT - 1.0),
        near: chance(n, 2),
        toward: Vec3::new(turn.cos(), up, turn.sin()).normalize(),
    }
}

/// How bright the lightning is `t` seconds in, nought to one, and the way to
/// it.
fn flash(t: f32) -> (f32, Vec3) {
    let Strike {
        at: struck,
        near,
        toward,
    } = strike_in((t / SLOT).floor().max(0.0) as u32);
    let near = 0.35 + 0.65 * near;
    let bright: f32 = STROKES
        .iter()
        .map(|(after, share)| {
            let since = t - struck - after;
            match since >= 0.0 {
                true => share * (-since / FADES).exp(),
                false => 0.0,
            }
        })
        .sum();
    (bright.min(1.0) * near, toward)
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Bolt,
        DirectionalLight {
            color: COLOUR,
            illuminance: 0.0,
            shadow_maps_enabled: false,
            ..default()
        },
        bevy::light::SunDisk {
            angular_size: 0.0,
            intensity: 0.0,
        },
        Visibility::Hidden,
    ));
}

/// Of a storm, past which it strikes.
pub const STORMS: f32 = 0.2;
/// Under this much of its brightest a flash is over.
const OVER: f32 = 0.004;

fn strike(
    time: Res<Time>,
    falling: Res<Falling>,
    (day, roofed): (Option<Res<Day>>, Option<Res<Roofed>>),
    mut now: ResMut<Flash>,
    mut bolt: Query<(&mut DirectionalLight, &mut Transform, &mut Visibility), With<Bolt>>,
) {
    let (bright, toward) = match falling.storm > STORMS {
        true => flash(time.elapsed_secs()),
        false => (0.0, Vec3::Y),
    };
    let lit = bright > OVER;
    if !lit && now.lux == 0.0 {
        return;
    }
    let gain = day.map_or(1.0, |day| day.gain());
    // The light goes through walls: under a roof it is let in by as much as
    // is open overhead.
    let open = 1.0 - 0.85 * roofed.map_or(0.0, |roofed| roofed.0);
    let lux = match lit {
        true => LUX * bright / gain,
        false => 0.0,
    };
    *now = Flash { lux, toward };
    for (mut light, mut at, mut seen) in &mut bolt {
        light.illuminance = lux * open;
        *at = Transform::from_translation(toward).looking_at(Vec3::ZERO, Vec3::Y);
        seen.set_if_neq(match lit {
            true => Visibility::Visible,
            false => Visibility::Hidden,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_strikes_once_a_slot_and_is_dark_between() {
        for slot in 0..40 {
            let seen: Vec<f32> = (0..(SLOT * 100.0) as u32)
                .map(|n| flash(slot as f32 * SLOT + n as f32 * 0.01).0)
                .collect();
            assert!(seen.iter().any(|b| *b > 0.2), "slot {slot} strikes");
            let dark = seen.iter().filter(|b| **b < 0.01).count();
            assert!(dark * 10 > seen.len() * 8, "slot {slot} is mostly dark");
        }
    }

    #[test]
    fn it_comes_down_from_the_sky() {
        for t in 0..200 {
            assert!(flash(t as f32).1.y > 0.4);
        }
    }
}
