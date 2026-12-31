//! Dust kicked up off dry earth: a puff that lifts, spreads and settles, its
//! own short-lived entity as a footprint is. Sent as [`Kicked`] by whatever
//! knows where it struck the ground, so nothing here asks who did.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::world::chunk::world_to_tile;
use crate::world::terrain::{ground_tone, is_damp, is_dirt, is_water};

/// Something struck dry earth at `at`, in world pixels, moving `heading`: the
/// dust drifts back off it.
#[derive(Message)]
pub struct Kicked {
    pub at: Vec2,
    pub heading: Vec2,
}

/// Whether a point is earth dry enough to give off dust: not grass, which
/// holds it, nor mud or water.
pub fn dusty(at: Vec2) -> bool {
    let tile = world_to_tile(at);
    is_dirt(tile) && !is_damp(tile) && !is_water(tile)
}

/// A puff growing, `#` where it is thick. Grown a shape at a time rather than
/// scaled, which would put its pixels between the screen's.
const SHAPES: [&[&str]; 3] = [
    &[
        ".#.", //
        "###", //
    ],
    &[
        ".##.", //
        "####", //
        ".##.", //
    ],
    &[
        "..##..", //
        ".#..##", //
        "#....#", //
        ".##.#.", //
    ],
];

/// Seconds a puff hangs, world pixels it lifts and drifts back in that time,
/// and how thick it is when kicked up.
const LIFE: f32 = 0.8;
const LIFTS: f32 = 6.0;
const DRIFTS: f32 = 5.0;
const THICK: f32 = 0.7;

/// How far toward pale the earth's own tone a puff of it is: dust is the
/// ground dried and lifted into the light.
const PALE: f32 = 0.45;
const PALEST: [f32; 3] = [232.0, 220.0, 196.0];

#[derive(Resource)]
struct Puffs([Handle<Image>; SHAPES.len()]);

#[derive(Component)]
struct Mote {
    age: f32,
    from: Vec2,
    drift: Vec2,
}

pub struct DustPlugin;

impl Plugin for DustPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Kicked>()
            .add_systems(Startup, build)
            .add_systems(Update, (kick, settle).chain().in_set(GameSet::Present));
    }
}

fn shape_image(rows: &[&str]) -> Image {
    let width = rows[0].len() as u32;
    let height = rows.len() as u32;
    let data = rows
        .iter()
        .flat_map(|row| row.chars())
        .flat_map(|c| [255, 255, 255, if c == '#' { 255 } else { 0 }])
        .collect();
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn build(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(Puffs(SHAPES.map(|rows| images.add(shape_image(rows)))));
}

/// The earth at `at`'s tone, paled.
fn tone(at: Vec2) -> Color {
    let [r, g, b] = ground_tone(world_to_tile(at)).map(f32::from);
    let pale = |from: f32, to: f32| (from + (to - from) * PALE) / 255.0;
    Color::srgb(pale(r, PALEST[0]), pale(g, PALEST[1]), pale(b, PALEST[2]))
}

fn kick(mut commands: Commands, puffs: Res<Puffs>, mut kicked: MessageReader<Kicked>) {
    for kick in kicked.read() {
        commands.spawn((
            Mote {
                age: 0.0,
                from: kick.at,
                drift: -kick.heading.normalize_or_zero() * DRIFTS,
            },
            Sprite {
                image: puffs.0[0].clone(),
                color: tone(kick.at).with_alpha(THICK),
                ..default()
            },
            Anchor::BOTTOM_CENTER,
            crate::iso::Overhangs,
            Transform::from_translation(kick.at.extend(0.0)),
        ));
    }
}

/// How far through its life a puff is drawn: which shape, how high, how
/// thick.
fn drawn(t: f32) -> (usize, f32, f32) {
    let shape = ((t * SHAPES.len() as f32) as usize).min(SHAPES.len() - 1);
    let lift = LIFTS * (1.0 - (1.0 - t) * (1.0 - t));
    (shape, lift.round(), THICK * (1.0 - t) * (1.0 - t))
}

fn settle(
    mut commands: Commands,
    time: Res<Time>,
    puffs: Res<Puffs>,
    mut motes: Query<(Entity, &mut Mote, &mut Sprite, &mut Anchor, &mut Transform)>,
) {
    for (mote, mut puff, mut sprite, mut anchor, mut at) in &mut motes {
        puff.age += time.delta_secs();
        let t = puff.age / LIFE;
        if t >= 1.0 {
            commands.entity(mote).despawn();
            continue;
        }
        let (shape, lift, thick) = drawn(t);
        if sprite.image != puffs.0[shape] {
            sprite.image = puffs.0[shape].clone();
        }
        if sprite.color.alpha() != thick {
            sprite.color.set_alpha(thick);
        }
        let height = SHAPES[shape].len() as f32;
        let lifted = Anchor(Vec2::new(0.0, -0.5 - lift / height));
        if *anchor != lifted {
            *anchor = lifted;
        }
        let here = (puff.from + puff.drift * t).round().extend(0.0);
        if at.translation != here {
            at.translation = here;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_puff_grows_lifts_and_thins_to_nothing() {
        let mut was = drawn(0.0);
        assert_eq!(was, (0, 0.0, THICK));
        for step in 1..100 {
            let now = drawn(step as f32 / 100.0);
            assert!(now.0 >= was.0, "shrank at {step}");
            assert!(now.1 >= was.1, "sank at {step}");
            assert!(now.2 < was.2, "thickened at {step}");
            was = now;
        }
        assert_eq!(was.0, SHAPES.len() - 1);
        assert!(was.2 < 0.01, "still {} thick at the end", was.2);
    }

    #[test]
    fn every_shape_is_a_rectangle_of_ink() {
        for rows in SHAPES {
            assert!(rows.iter().all(|row| row.len() == rows[0].len()));
            assert!(rows.iter().any(|row| row.contains('#')));
        }
    }

    #[test]
    fn dust_is_paler_than_the_earth_it_rises_off() {
        let mut checked = 0;
        for x in -40..40 {
            for y in -40..40 {
                let at = Vec2::new(x as f32, y as f32) * 16.0;
                if !dusty(at) {
                    continue;
                }
                let earth = ground_tone(world_to_tile(at));
                let dust = tone(at).to_srgba();
                let dust = [dust.red, dust.green, dust.blue].map(|c| (c * 255.0).round() as u8);
                assert!(
                    (0..3).all(|c| dust[c] >= earth[c]),
                    "{dust:?} over {earth:?}"
                );
                checked += 1;
            }
        }
        assert!(checked > 0, "no dry earth in the sample");
    }
}
