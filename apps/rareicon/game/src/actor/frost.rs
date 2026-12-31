//! A frost burst: ice rising out of the ground at a point, held, and falling
//! away, played once. Asked for by place alone, so anything can raise one --
//! a wand's shard where it breaks today.

use crate::iso::Sprite;
use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::GameSet;

/// Rising, held, falling away, in one strip.
pub(crate) const BURST: &str = "effects/frost-burst.png";
pub(crate) const CELL: UVec2 = UVec2::splat(32);
pub(crate) const FRAMES: usize = 36;
pub(crate) const SECONDS: f32 = 0.035;

/// A burst wanted at a point on the ground, in world units.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Frost {
    pub at: Vec2,
}

#[derive(Resource)]
struct FrostArt {
    sheet: Handle<Image>,
    grid: Handle<TextureAtlasLayout>,
}

#[derive(Component, Debug)]
struct Burst {
    step: usize,
    frame: Timer,
}

pub struct FrostPlugin;

impl Plugin for FrostPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Frost>()
            .add_systems(Startup, load)
            .add_systems(Update, (raise, play).chain().in_set(GameSet::Present));
    }
}

fn load(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut grids: ResMut<Assets<TextureAtlasLayout>>,
) {
    commands.insert_resource(FrostArt {
        sheet: assets.load(BURST),
        grid: grids.add(TextureAtlasLayout::from_grid(
            CELL,
            FRAMES as u32,
            1,
            None,
            None,
        )),
    });
}

/// Centred where the shard broke, at the height it flies: stood on the ground,
/// the burst rose above and away from the break it was played for.
fn raise(mut commands: Commands, art: Option<Res<FrostArt>>, mut asked: MessageReader<Frost>) {
    let Some(art) = art else {
        asked.clear();
        return;
    };
    for frost in asked.read() {
        commands.spawn((
            Burst {
                step: 0,
                frame: Timer::from_seconds(SECONDS, TimerMode::Repeating),
            },
            Sprite {
                image: art.sheet.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: art.grid.clone(),
                    index: 0,
                }),
                ..default()
            },
            Anchor(Vec2::new(0.0, -crate::actor::shard::CHEST / CELL.y as f32)),
            crate::iso::Aloft(crate::actor::shard::CHEST),
            Transform::from_translation(frost.at.extend(0.0)),
        ));
    }
}

fn play(
    mut commands: Commands,
    time: Res<Time>,
    mut bursts: Query<(Entity, &mut Burst, &mut Sprite)>,
) {
    for (entity, mut burst, mut sprite) in &mut bursts {
        if !burst.frame.tick(time.delta()).just_finished() {
            continue;
        }
        burst.step += 1;
        if burst.step >= FRAMES {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = burst.step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_plays_once_and_is_gone() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Frost>()
            .add_systems(Update, play);
        let burst = app
            .world_mut()
            .spawn((
                Burst {
                    step: 0,
                    frame: Timer::from_seconds(SECONDS, TimerMode::Repeating),
                },
                Sprite::default(),
            ))
            .id();
        let step = std::time::Duration::from_secs_f32(SECONDS * 1.01);
        for _ in 0..FRAMES - 1 {
            app.world_mut().resource_mut::<Time>().advance_by(step);
            app.update();
        }
        assert!(app.world().get_entity(burst).is_ok(), "it ended early");
        app.world_mut().resource_mut::<Time>().advance_by(step);
        app.update();
        assert!(app.world().get_entity(burst).is_err(), "it played on");
    }

    #[test]
    fn the_strip_is_as_long_as_its_frames_where_the_art_is() {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(BURST);
        let Ok(bytes) = std::fs::read(at) else {
            return;
        };
        // A PNG's IHDR: width then height, big-endian, from byte 16.
        let size = |from: usize| {
            u32::from_be_bytes([
                bytes[from],
                bytes[from + 1],
                bytes[from + 2],
                bytes[from + 3],
            ])
        };
        assert_eq!(
            UVec2::new(size(16), size(20)),
            UVec2::new(CELL.x * FRAMES as u32, CELL.y)
        );
    }
}
