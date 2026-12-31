//! A trooper as the server's airdrop has it: gone from sight in its
//! warship's hold, and drawn up in the air under its canopy while it comes
//! down. What it is doing is `memao::decide`'s, off the same [`Descent`].

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use rareicon_world::airdrop::{Coming, Descent, Embarked, LANDING};
use rareicon_world::noise::smoothstep;

use crate::GameSet;
use crate::actor::shadow::{self, Caster, Lit, Pool};
use crate::iso::{K, Perched, Turns, view};

pub struct AirdropPlugin;

impl Plugin for AirdropPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, paint).add_systems(
            Update,
            (hold, aloft, landed, (open, sway, unlit).chain()).in_set(GameSet::Present),
        );
    }
}

/// Nobody sees into the hold.
fn hold(
    mut embarked: Query<&mut Visibility, With<Embarked>>,
    mut out: RemovedComponents<Embarked>,
    mut shown: Query<&mut Visibility, Without<Embarked>>,
) {
    for mut visibility in &mut embarked {
        visibility.set_if_neq(Visibility::Hidden);
    }
    for trooper in out.read() {
        if let Ok(mut visibility) = shown.get_mut(trooper) {
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
}

/// A trooper coming down is drawn as high as its glide has it, in art pixels
/// up the screen: a tile of height is as far up it as the view tilts it.
fn aloft(mut commands: Commands, troopers: Query<(Entity, &Descent, Option<&Perched>)>) {
    let now = crate::iso::now();
    let up_the_screen = (view() * Vec3::Y).y * K;
    for (trooper, descent, was) in &troopers {
        let perched = Perched {
            up: descent.up_at(now) * up_the_screen,
            nearer: 0.0,
        };
        if was != Some(&perched) {
            commands.entity(trooper).insert(perched);
        }
    }
}

/// Down, and drawn standing on the ground again, its canopy gone.
fn landed(
    mut commands: Commands,
    mut down: RemovedComponents<Descent>,
    chutes: Query<&Chute>,
    lit: Query<(), (With<Lit>, Without<Caster>)>,
) {
    for trooper in down.read() {
        if let Ok(chute) = chutes.get(trooper) {
            for part in [chute.canopy, chute.shade] {
                if let Ok(mut part) = commands.get_entity(part) {
                    part.despawn();
                }
            }
        }
        let unlit = lit.contains(trooper);
        if let Ok(mut trooper) = commands.get_entity(trooper) {
            trooper.remove::<(Perched, Chute)>();
            if unlit {
                trooper.insert(Caster);
            }
        }
    }
}

/// Canopy art width and height, in art pixels.
const WIDE: u32 = 36;
const TALL: u32 = 36;
/// Rows of it the dome takes; the risers hang below.
const DOME: u32 = 14;
/// Where the risers meet the hands, above the feet: a figure's arms up.
const RISERS_END: f32 = 26.0;
/// Under the body's own layers, so its hands are over the cords.
const BEHIND: f32 = -2.0 * crate::actor::memao::STACK;

/// Seconds out of the door before the canopy is full.
const OPENING: f32 = 0.35;
/// The swing under the canopy: how far either way, in radians, and how long
/// once there and back.
const SWING: f32 = 0.14;
const SWING_SECONDS: f32 = 2.6;
/// Tiles up at which the canopy's shadow is at its faintest and smallest.
const HIGH: f32 = 12.0;

#[derive(Resource)]
struct ChuteArt {
    canopy: Handle<Image>,
    shade: Handle<Image>,
}

/// A trooper's canopy and the shadow it throws, hung off it while it comes
/// down.
#[derive(Component, Debug)]
struct Chute {
    canopy: Entity,
    shade: Entity,
}

#[derive(Component, Debug)]
struct Canopy;

#[derive(Component, Debug)]
struct Shade;

fn paint(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(ChuteArt {
        canopy: images.add(canopy_art()),
        shade: images.add(shadow::pool_art(15.0, 160)),
    });
}

/// Drawn here rather than shipped in a pack: a dome of six gores, red and
/// cream, lit from the upper left as every figure is, on four cords.
fn canopy_art() -> Image {
    const RED: [u8; 3] = [0xa8, 0x3a, 0x32];
    const CREAM: [u8; 3] = [0xe6, 0xd6, 0xae];
    const LINE: [u8; 4] = [0x3a, 0x22, 0x1c, 0xff];
    const CORD: [u8; 4] = [0x4e, 0x3e, 0x2c, 0xff];
    let (wide, tall) = (WIDE as usize, TALL as usize);
    let middle = WIDE as f32 / 2.0;
    let rx = middle - 1.0;
    let dome = DOME as f32;
    let inside = |x: i32, y: i32| -> bool {
        if x < 0 || y < 0 || x >= WIDE as i32 || y >= DOME as i32 {
            return false;
        }
        let u = (x as f32 + 0.5 - middle) / rx;
        let v = (dome - (y as f32 + 0.5)) / dome;
        // The lip scallops up between the cords, as cloth does pulled taut.
        let scallop = (u * 3.0 * std::f32::consts::PI).cos().abs() * 0.12;
        u * u + v * v <= 1.0 && v >= scallop
    };
    let mut data = vec![0u8; wide * tall * 4];
    let mut put = |x: i32, y: i32, rgba: [u8; 4]| {
        if (0..WIDE as i32).contains(&x) && (0..TALL as i32).contains(&y) {
            let at = (y as usize * wide + x as usize) * 4;
            data[at..at + 4].copy_from_slice(&rgba);
        }
    };
    let lip = DOME as f32 - 1.0;
    for (from, to) in [(-0.92, -3.0), (-0.4, -1.0), (0.4, 1.0), (0.92, 3.0)] {
        let (a, b) = (
            Vec2::new(middle + from * rx, lip),
            Vec2::new(middle + to, TALL as f32 - 1.0),
        );
        let steps = (b - a).abs().max_element().ceil() as i32;
        for step in 0..=steps {
            let at = a.lerp(b, step as f32 / steps as f32);
            put(at.x.floor() as i32, at.y.floor() as i32, CORD);
        }
    }
    for y in 0..DOME as i32 {
        for x in 0..WIDE as i32 {
            if !inside(x, y) {
                continue;
            }
            let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|(dx, dy)| !inside(x + dx, y + dy));
            if edge {
                put(x, y, LINE);
                continue;
            }
            let u = (x as f32 + 0.5 - middle) / rx;
            let v = (dome - (y as f32 + 0.5)) / dome;
            let across = (u / (1.0 - v * v).max(0.05).sqrt()).clamp(-1.0, 1.0);
            let gore = ((across.asin() / std::f32::consts::PI + 0.5) * 6.0).floor() as i32;
            let cloth = if gore % 2 == 0 { RED } else { CREAM };
            let lit = 1.0 + 0.18 * (v - 0.4) - 0.22 * across;
            let shade = |c: u8| (f32::from(c) * lit).clamp(0.0, 255.0) as u8;
            put(
                x,
                y,
                [shade(cloth[0]), shade(cloth[1]), shade(cloth[2]), 0xff],
            );
        }
    }
    Image::new(
        Extent3d {
            width: WIDE,
            height: TALL,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// A canopy for every trooper out of the door that has none yet: one that
/// came into sight mid-glide gets one as surely as one seen jumping.
fn open(
    mut commands: Commands,
    art: Option<Res<ChuteArt>>,
    troopers: Query<Entity, (With<Descent>, Without<Chute>, Without<Embarked>)>,
) {
    let Some(art) = art else {
        return;
    };
    for trooper in &troopers {
        let canopy = commands
            .spawn((
                Canopy,
                Sprite::from_image(art.canopy.clone()),
                Anchor::BOTTOM_CENTER,
                Turns,
                Transform::from_xyz(0.0, RISERS_END, BEHIND),
                Visibility::Inherited,
            ))
            .id();
        let shade = commands
            .spawn((
                Shade,
                Pool,
                Sprite::from_image(art.shade.clone()),
                Transform::from_xyz(0.0, 0.0, shadow::POOL_Z),
                Visibility::Inherited,
            ))
            .id();
        commands
            .entity(trooper)
            .add_children(&[canopy, shade])
            .insert(Chute { canopy, shade });
    }
}

/// Where a canopy is: opening out of the door, swinging the trooper under it
/// on the way down, and spilling its air and folding over once it is down.
/// Off the world clock and the jump alone, so every end draws one swing.
#[allow(clippy::type_complexity)]
fn sway(
    troopers: Query<(&Descent, &Chute)>,
    mut canopies: Query<(&mut Transform, &mut Sprite), (With<Canopy>, Without<Shade>)>,
    mut shades: Query<(&mut Transform, &mut Sprite), (With<Shade>, Without<Canopy>)>,
) {
    let now = crate::iso::now();
    for (descent, chute) in &troopers {
        let since = (now.elapsed - descent.jumped.elapsed) as f32;
        let glide = descent.glide() as f32;
        let (spread, swing, fold) = match descent.coming(now) {
            Coming::Gliding => {
                let opened = smoothstep(0.0, OPENING, since);
                let phase = since / SWING_SECONDS * std::f32::consts::TAU;
                // Settling as it nears the ground, so it lands upright.
                let settle = smoothstep(0.0, 1.5, glide - since);
                (opened, SWING * phase.sin() * settle, 0.0)
            }
            Coming::Landing => (1.0, 0.0, ((since - glide) / LANDING as f32).clamp(0.0, 1.0)),
            Coming::Down => (1.0, 0.0, 1.0),
        };
        let side = if descent.drift().x < 0.0 { -1.0 } else { 1.0 };
        if let Ok((mut transform, mut sprite)) = canopies.get_mut(chute.canopy) {
            let wanted = Transform {
                translation: Vec3::new(side * 10.0 * fold, RISERS_END * (1.0 - fold), BEHIND),
                rotation: Quat::from_rotation_z(swing - side * 1.1 * fold),
                scale: Vec3::new(
                    (0.3 + 0.7 * spread) * (1.0 + 0.3 * fold),
                    (0.2 + 0.8 * spread) * (1.0 - 0.7 * fold),
                    1.0,
                ),
            };
            if *transform != wanted {
                *transform = wanted;
            }
            let color = Color::srgba(1.0, 1.0, 1.0, 1.0 - fold * fold);
            if sprite.color != color {
                sprite.color = color;
            }
        }
        if let Ok((mut transform, mut sprite)) = shades.get_mut(chute.shade) {
            let near = 1.0 - (descent.up_at(now) / HIGH).clamp(0.0, 1.0);
            let size = (0.35 + 0.65 * near) * (0.3 + 0.7 * spread) * (1.0 - 0.5 * fold);
            let wanted = Transform::from_xyz(0.0, 0.0, shadow::POOL_Z)
                .with_scale(Vec3::new(size, size, 1.0));
            if *transform != wanted {
                *transform = wanted;
            }
            let color = Color::srgba(1.0, 1.0, 1.0, (0.3 + 0.7 * near) * (1.0 - fold));
            if sprite.color != color {
                sprite.color = color;
            }
        }
    }
}

/// Up under its canopy, a trooper throws the canopy's shadow rather than its
/// own: the body's, laid at its feet, read as a figure standing on the ground
/// under one in the air. It has its own back the moment it touches down.
fn unlit(mut commands: Commands, mut troopers: Query<(Entity, &Descent, &mut Lit, Has<Caster>)>) {
    let now = crate::iso::now();
    for (trooper, descent, mut lit, casting) in &mut troopers {
        let up = descent.coming(now) == Coming::Gliding;
        match (up, casting) {
            (true, true) => {
                commands.entity(trooper).remove::<Caster>();
            }
            (false, false) => {
                commands.entity(trooper).insert(Caster);
            }
            _ => {}
        }
        if up && lit.strength != 0.0 {
            lit.strength = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canopy_is_cloth_up_top_and_cords_below() {
        let art = canopy_art();
        let data = art.data.expect("painted");
        let alpha = |x: u32, y: u32| data[((y * WIDE + x) * 4 + 3) as usize];
        assert_eq!(alpha(WIDE / 2, DOME / 2), 0xff, "no cloth in the dome");
        assert_eq!(alpha(0, TALL - 1), 0, "a corner was filled in");
        let cords = (0..WIDE).filter(|x| alpha(*x, TALL - 1) > 0).count();
        assert!(cords > 0, "the cords do not reach the hands");
    }
}
