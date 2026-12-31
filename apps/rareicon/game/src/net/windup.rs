//! A creature's blow marked on the ground from the moment it begins: a ring as
//! far as the blow lands, filling until it does. The server holds every bite
//! for its row's wind-up and lets a body that steps out of the ring go, and
//! nothing said so -- a bite was only seen once it had landed.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use mmorpg_net::dim2::Beast;

use crate::GameSet;
use crate::actor::combat::Swung;
use crate::actor::shadow::GROUND_SQUASH;
use crate::actor::vitals::Dead;

/// Art pixels across the ring's art: drawn once and stretched to each reach.
const ART: f32 = 64.0;
/// Art pixels of the ring's rim.
const RIM: f32 = 2.5;
const RED: [u8; 3] = [214, 52, 40];
const RIM_ALPHA: f32 = 170.0;
const FILL_ALPHA: f32 = 90.0;
/// Under the creature's art and its contact pool.
const UNDER: f32 = -0.0001;

#[derive(Resource)]
struct MarkArt {
    rim: Handle<Image>,
    fill: Handle<Image>,
}

/// A blow being wound up, on the ring it is drawn as.
#[derive(Component, Debug)]
struct Mark {
    across: Vec2,
    whole: f32,
    gone: f32,
}

/// The ring's filling.
#[derive(Component, Debug)]
struct Filling;

pub struct WindupPlugin;

impl Plugin for WindupPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, draw)
            .add_systems(Update, (raise, fill).chain().in_set(GameSet::Present));
    }
}

fn draw(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(MarkArt {
        rim: images.add(ring(|away| {
            (1.0 - RIM / (ART / 2.0)..=1.0)
                .contains(&away)
                .then_some(RIM_ALPHA)
        })),
        fill: images.add(ring(|away| (away <= 1.0).then_some(FILL_ALPHA))),
    });
}

/// A red ellipse lying on the ground, its alpha at each point `away` from the
/// middle out to the rim at one.
fn ring(alpha: impl Fn(f32) -> Option<f32>) -> Image {
    let radius = Vec2::new(ART / 2.0, ART / 2.0 * GROUND_SQUASH);
    let width = ART as u32 + 2;
    let height = (ART * GROUND_SQUASH).ceil() as u32 + 2;
    let middle = Vec2::new(width as f32, height as f32) / 2.0;
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let away = ((at - middle) / radius).length();
            let a = alpha(away).unwrap_or(0.0).clamp(0.0, 255.0) as u8;
            data.extend_from_slice(&[RED[0], RED[1], RED[2], a]);
        }
    }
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

/// How big on the ground a ring of `reach` is drawn.
fn across(reach: f32) -> Vec2 {
    Vec2::new(reach * 2.0, reach * 2.0 * GROUND_SQUASH)
}

/// A ring under every creature that begins a blow, as wide as the blow lands
/// and gone when it has. Without a [`Beast`] it is somebody of the realm, and
/// whom they strike is no player.
fn raise(
    mut commands: Commands,
    art: Option<Res<MarkArt>>,
    mut swings: MessageReader<Swung>,
    beasts: Query<(&Beast, Option<&Children>), Without<Dead>>,
    marks: Query<(), With<Mark>>,
) {
    let Some(art) = art else {
        swings.clear();
        return;
    };
    for swing in swings.read() {
        let Ok((beast, children)) = beasts.get(swing.who) else {
            continue;
        };
        let Some(fighter) = beast.npc.fighter() else {
            continue;
        };
        // A blow begun before the last landed is one ring, wound up again.
        for child in children.into_iter().flatten() {
            if marks.contains(*child) {
                commands.entity(*child).despawn();
            }
        }
        let across = across(fighter.reach * fighter.misses_past);
        commands.entity(swing.who).with_children(|ring| {
            ring.spawn((
                Mark {
                    across,
                    whole: fighter.windup,
                    gone: 0.0,
                },
                Sprite {
                    image: art.rim.clone(),
                    custom_size: Some(across),
                    ..default()
                },
                crate::iso::Lies,
                Transform::from_xyz(0.0, 0.0, UNDER),
            ))
            .with_child((
                Filling,
                Sprite {
                    image: art.fill.clone(),
                    custom_size: Some(Vec2::ZERO),
                    ..default()
                },
                crate::iso::Lies,
                Transform::from_xyz(0.0, 0.0, UNDER),
            ));
        });
    }
}

/// Fills each ring over its wind-up and takes it up when the blow lands.
fn fill(
    mut commands: Commands,
    time: Res<Time>,
    mut marks: Query<(Entity, &mut Mark, &Children)>,
    mut fillings: Query<&mut Sprite, With<Filling>>,
) {
    for (ring, mut mark, children) in &mut marks {
        mark.gone += time.delta_secs();
        if mark.gone >= mark.whole {
            commands.entity(ring).despawn();
            continue;
        }
        let share = (mark.gone / mark.whole).clamp(0.0, 1.0);
        for child in children {
            if let Ok(mut sprite) = fillings.get_mut(*child) {
                sprite.custom_size = Some(mark.across * share);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::Creature;
    use rareicon_world::sheet::{NpcId, SLIMES};

    fn a_world() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Image>>()
            .add_message::<Swung>()
            .add_systems(Startup, draw)
            .add_systems(Update, (raise, fill).chain());
        app.update();
        app
    }

    fn rings(app: &mut App) -> Vec<f32> {
        app.world_mut()
            .query::<&Mark>()
            .iter(app.world())
            .map(|mark| mark.across.x)
            .collect()
    }

    /// A slime's bite is ringed as far as it lands, and the ring is gone
    /// once it has.
    #[test]
    fn a_bite_is_ringed_until_it_lands() {
        let mut app = a_world();
        let slime = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Slime, 0, IVec2::ZERO, 0),
                Transform::default(),
            ))
            .id();
        let fighter = NpcId::of(SLIMES[0]).fighter().unwrap();
        app.world_mut().write_message(Swung {
            who: slime,
            toward: Vec2::X,
        });
        app.update();
        assert_eq!(rings(&mut app), [fighter.reach * fighter.misses_past * 2.0]);

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(fighter.windup * 1.01));
        app.update();
        assert!(rings(&mut app).is_empty(), "the ring outlived the bite");
    }

    /// A body of the realm swinging is nothing a player steps out of.
    #[test]
    fn a_swing_by_anybody_but_a_creature_is_not_ringed() {
        let mut app = a_world();
        let guard = app.world_mut().spawn(Transform::default()).id();
        app.world_mut().write_message(Swung {
            who: guard,
            toward: Vec2::X,
        });
        app.update();
        assert!(rings(&mut app).is_empty());
    }
}
