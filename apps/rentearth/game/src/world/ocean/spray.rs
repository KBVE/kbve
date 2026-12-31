//! Spray: droplets thrown up where white water breaks, where a bore strikes
//! what stands in it, and where something falls in. The foam on the surface
//! says the water is white; only something leaving it says it hit.
//!
//! Where a wave is breaking is asked of the CPU's sea (`waves::sea`) at
//! points scattered round the camera each frame, so the spray rises from
//! the crest the shader draws; what strikes the water leaves a splash with
//! the ripples (`Ripples::splash`), taken up here.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::ripples::Ripples;
use super::waves;
use crate::actors::camera::{Eye, Orbit};
use crate::world::terrain::SEA;
use crate::world::terrain::shore::Shore;

/// Droplets in the air at once, at most.
const MOST: usize = 3000;
/// How far round the camera's focus breaking water is looked for, and how
/// many places are tried in a sixtieth of a second.
const REACH: f32 = 16.0;
const TRIES: f32 = 260.0;
const GRAVITY: f32 = 9.81;
/// Puffs of mist hanging at once, at most, and the stages one fades through.
const HAZE: usize = 160;
const FADES: [f32; 2] = [0.16, 0.08];

pub struct SprayPlugin;

impl Plugin for SprayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(Update, (throw, fly, drift).chain());
    }
}

#[derive(Component)]
struct Droplet {
    velocity: Vec3,
    age: f32,
    life: f32,
    size: f32,
}

/// The finest of the spray, too small to draw a drop at a time: a soft puff
/// that hangs where the water broke, spreads and thins away.
#[derive(Component)]
struct Mist {
    velocity: Vec3,
    age: f32,
    life: f32,
    size: f32,
    stage: usize,
}

#[derive(Resource)]
struct Kit {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    puff: Handle<Mesh>,
    /// A puff's material fresh and thinned: each shared by all the puffs at
    /// that stage, since a material's alpha is not an entity's.
    haze: [Handle<StandardMaterial>; 2],
    /// Puffs asked for and not yet in the air: where, and how they drift.
    rising: Vec<(Vec3, Vec3)>,
    dice: u32,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok(ball) = Sphere::new(1.0).mesh().ico(1) else {
        return;
    };
    // A puff is a card turned to the eye, white and thinning to nothing at
    // its rim.
    const SIDE: usize = 32;
    let mut soft = Vec::with_capacity(SIDE * SIDE * 4);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let at = (Vec2::new(i as f32, j as f32) + 0.5) / SIDE as f32 * 2.0 - 1.0;
            let thin = (1.0 - at.length()).clamp(0.0, 1.0);
            soft.extend([255, 255, 255, (thin * thin * 255.0) as u8]);
        }
    }
    let soft = images.add(Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        soft,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ));
    let haze = FADES.map(|alpha| {
        materials.add(StandardMaterial {
            base_color: Color::srgba(0.95, 0.97, 0.98, alpha),
            base_color_texture: Some(soft.clone()),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            alpha_mode: AlphaMode::Blend,
            depth_bias: 200.0,
            double_sided: true,
            cull_mode: None,
            ..default()
        })
    });
    commands.insert_resource(Kit {
        mesh: meshes.add(ball),
        // Blended, so a droplet is not in the depth the sea reads for what
        // stands in it, and biased toward the eye in the order blended
        // things are drawn: the sea is blended too and its mesh is nearer,
        // so it was drawn after the spray and over it, and spray showed
        // only against the land.
        material: materials.add(StandardMaterial {
            base_color: Color::srgba(0.94, 0.97, 0.98, 0.7),
            perceptual_roughness: 1.0,
            alpha_mode: AlphaMode::Blend,
            depth_bias: 200.0,
            ..default()
        }),
        puff: meshes.add(Rectangle::new(1.0, 1.0)),
        haze,
        rising: Vec::new(),
        dice: 0,
    });
}

/// A number from nought to one, and the dice moved on (xorshift).
fn roll(dice: &mut u32) -> f32 {
    if *dice == 0 {
        *dice = 0x9e37_79b9;
    }
    *dice ^= *dice << 13;
    *dice ^= *dice >> 17;
    *dice ^= *dice << 5;
    (*dice >> 8) as f32 / (1u32 << 24) as f32
}

/// Metres over the sea within which the surf is looked for spray.
const SPRAY_SEEN: f32 = 60.0;

fn throw(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    orbit: Res<Orbit>,
    shore: Option<Res<Shore>>,
    kit: Option<ResMut<Kit>>,
    mut ripples: ResMut<Ripples>,
    droplets: Query<(), With<Droplet>>,
) {
    let splashes = ripples.splashed();
    let (Some(shore), Some(mut kit)) = (shore, kit) else {
        return;
    };
    let mut dice = kit.dice;
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let mut room = MOST.saturating_sub(droplets.iter().count());
    let mut rising = Vec::new();
    let mut drop = |at: Vec3, velocity: Vec3, size: f32, life: f32| {
        if room == 0 {
            return;
        }
        room -= 1;
        commands.spawn((
            Droplet {
                velocity,
                age: 0.0,
                life,
                size,
            },
            Mesh3d(kit.mesh.clone()),
            MeshMaterial3d(kit.material.clone()),
            Transform::from_translation(at).with_scale(Vec3::splat(size)),
            NotShadowCaster,
        ));
    };
    for (at, drops) in splashes {
        // A struck sea goes up as many fine drops, not a few round ones; and
        // as drops only. A splash's few puffs of mist, with no crowd of others
        // to be lost in, hung over it as glowing balls.
        let fine = drops * 4.0;
        let whole = fine.floor() as usize + usize::from(roll(&mut dice) < fine.fract());
        let hard = drops.clamp(1.0, 30.0).sqrt();
        for _ in 0..whole {
            let turn = roll(&mut dice) * std::f32::consts::TAU;
            let out = 0.3 + 0.4 * hard * roll(&mut dice);
            let up = 1.2 + 0.7 * hard * roll(&mut dice);
            drop(
                at + Vec3::new(turn.cos(), 0.0, turn.sin()) * 0.3 * roll(&mut dice),
                Vec3::new(turn.cos() * out, up, turn.sin() * out),
                0.005 + 0.011 * roll(&mut dice),
                0.5 + 0.5 * roll(&mut dice),
            );
        }
    }
    let t = time.elapsed_secs_wrapped();
    // High over the sea none of its spray would be seen to rise, and
    // inland no surf breaks within reach.
    let inland = waves::bed(&shore, orbit.focus.xz()).y < -REACH * std::f32::consts::SQRT_2 - 1.0;
    let tries = match inland || orbit.focus.y > SEA + SPRAY_SEEN {
        true => 0,
        false => (TRIES * dt * 60.0).round() as usize,
    };
    for _ in 0..tries {
        let p =
            orbit.focus.xz() + (Vec2::new(roll(&mut dice), roll(&mut dice)) - 0.5) * 2.0 * REACH;
        // Only as the crest of a broken wave passes: its white water is
        // heaviest then, and falls off behind.
        let (depth, surf) = waves::surf(&shore, p, t);
        if depth < 0.08 || surf < 0.8 {
            continue;
        }
        let sea = waves::sea(&shore, p, t);
        let out = Vec2::new(
            super::waves::bed(&shore, p + Vec2::X).y - super::waves::bed(&shore, p - Vec2::X).y,
            super::waves::bed(&shore, p + Vec2::Y).y - super::waves::bed(&shore, p - Vec2::Y).y,
        )
        .normalize_or_zero();
        // A wave breaking in deeper water is the taller, and throws higher.
        let tall = (0.25 + sea.depth).min(1.5).sqrt();
        if roll(&mut dice) < 0.45 {
            let ashore = -out * (0.6 + 0.8 * roll(&mut dice));
            rising.push((
                Vec3::new(p.x, SEA + sea.offset.y + 0.25 * tall, p.y),
                Vec3::new(ashore.x, 0.5 + 0.6 * roll(&mut dice), ashore.y) * tall,
            ));
        }
        // Thrown ahead of the face as well as up: straight up it fell back
        // into the white water it rose from and was not seen against it.
        for _ in 0..6 {
            let ashore = -out * (2.2 + 2.2 * roll(&mut dice)) * tall;
            let astray = Vec2::new(roll(&mut dice) - 0.5, roll(&mut dice) - 0.5);
            drop(
                Vec3::new(
                    p.x + astray.x * 0.5,
                    SEA + sea.offset.y + 0.08,
                    p.y + astray.y * 0.5,
                ),
                Vec3::new(
                    ashore.x + astray.x * 0.9,
                    (1.4 + 2.6 * roll(&mut dice)) * tall,
                    ashore.y + astray.y * 0.9,
                ),
                0.007 + 0.013 * roll(&mut dice),
                0.5 + 0.5 * roll(&mut dice),
            );
        }
    }
    kit.dice = dice;
    kit.rising.extend(rising);
}

fn fly(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    mut droplets: Query<(Entity, &mut Transform, &mut Droplet)>,
) {
    let dt = time.delta_secs();
    for (entity, mut at, mut droplet) in &mut droplets {
        droplet.velocity.y -= GRAVITY * dt;
        let slowed = 1.0 - 0.8 * dt;
        droplet.velocity *= slowed;
        at.translation += droplet.velocity * dt;
        droplet.age += dt;
        let spent = droplet.age / droplet.life;
        at.scale = Vec3::splat(droplet.size * (1.0 - spent * spent).max(0.05));
        if spent >= 1.0 || (droplet.velocity.y < 0.0 && at.translation.y < SEA - 0.15) {
            commands.entity(entity).despawn();
        }
    }
}

fn drift(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    kit: Option<ResMut<Kit>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut mists: Query<(
        Entity,
        &mut Transform,
        &mut Mist,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let (Some(mut kit), Ok(eye)) = (kit, eye.single()) else {
        return;
    };
    let facing = eye.rotation();
    let dt = time.delta_secs();
    let mut dice = kit.dice;
    let room = HAZE.saturating_sub(mists.iter().count());
    for (at, velocity) in std::mem::take(&mut kit.rising).into_iter().take(room) {
        let size = 0.35 + 0.5 * roll(&mut dice);
        commands.spawn((
            Mist {
                velocity,
                age: 0.0,
                life: 1.0 + 0.9 * roll(&mut dice),
                size,
                stage: 0,
            },
            Mesh3d(kit.puff.clone()),
            MeshMaterial3d(kit.haze[0].clone()),
            Transform::from_translation(at)
                .with_rotation(facing)
                .with_scale(Vec3::splat(size * 0.45)),
            NotShadowCaster,
        ));
    }
    kit.dice = dice;
    for (entity, mut at, mut mist, mut material) in &mut mists {
        let slowed = 1.0 - 1.5 * dt;
        mist.velocity *= slowed;
        at.translation += mist.velocity * dt;
        mist.age += dt;
        let spent = mist.age / mist.life;
        if spent >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        at.rotation = facing;
        // It thins by one step, once, and goes by drawing in.
        let going = 1.0 - ((spent - 0.6) / 0.4).clamp(0.0, 1.0).powi(2);
        // And not in the eye's face: a puff is a card of lit, blended
        // pixels, and one hanging a metre off would cover the whole screen.
        let off = at.translation.distance(eye.translation());
        let clear = ((off - 3.0) / 4.0).clamp(0.0, 1.0);
        at.scale = Vec3::splat(mist.size * (0.45 + 0.9 * spent) * going * clear);
        if spent > 0.5 && mist.stage == 0 {
            mist.stage = 1;
            material.0 = kit.haze[1].clone();
        }
    }
}
