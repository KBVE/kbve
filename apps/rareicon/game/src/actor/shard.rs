//! A wand's ice shard: it leaves the wand, flies its heading at chest height,
//! and shatters where it stops; where it breaks on something -- a body, a
//! wall, rock -- a frost burst (`actor::frost`) rises. Run out of range with
//! nothing struck, it only shatters. The caster's own is flown here the moment
//! it is loosed, as
//! `actor::bolt` flies a bolt; the server's word on what it hit is the one
//! that counts online, and `vitals::strike` keeps this end's blow off a body
//! the server owns.

use crate::iso::Sprite;
use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::actor::frost::Frost;
use crate::actor::party::Ours;
use crate::actor::spell::{Spell, Woven};
use crate::actor::vitals::{Dead, Health, Hidden, Hurt, Inanimate};

/// One strip, three runs: let go, in flight, shattering.
pub(crate) const SHARD: &str = "effects/ice-shard.png";
pub(crate) const SHARD_CELL: UVec2 = UVec2::new(48, 32);
pub(crate) const LEAVING: std::ops::Range<usize> = 0..3;
pub(crate) const FLYING: std::ops::Range<usize> = 3..13;
pub(crate) const SHATTERING: std::ops::Range<usize> = 13..21;

pub(crate) const SHARD_SECONDS: f32 = 0.05;

/// The art's 48 pixels beside a 32-pixel figure read as a spear.
pub(crate) const SHARD_SCALE: f32 = 0.75;

/// Art pixels above the ground under it: chest height, the bolt's hand.
pub(crate) const CHEST: f32 = 14.0;

#[derive(Resource)]
struct ShardArt {
    shard: (Handle<Image>, Handle<TextureAtlasLayout>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Flying,
    Shattering,
}

#[derive(Component, Debug)]
pub struct Shard {
    phase: Phase,
    spell: Spell,
    from: Entity,
    toward: Vec2,
    /// Where it was loosed, whose level it flies at.
    began: Vec2,
    left: f32,
    step: usize,
    frame: Timer,
}

impl Shard {
    fn loosed(spell: Spell, from: Entity, toward: Vec2, began: Vec2) -> Self {
        Self {
            phase: Phase::Flying,
            spell,
            from,
            toward,
            began,
            left: spell.reach(),
            step: LEAVING.start,
            frame: Timer::from_seconds(SHARD_SECONDS, TimerMode::Repeating),
        }
    }

    /// The cell to draw now, and whether the shatter has played out.
    fn advance(&mut self) -> bool {
        match self.phase {
            Phase::Flying => {
                self.step += 1;
                if self.step >= FLYING.end {
                    self.step = FLYING.start;
                }
                false
            }
            Phase::Shattering => {
                self.step += 1;
                self.step >= SHATTERING.end
            }
        }
    }

    fn shatter(&mut self) {
        if self.phase != Phase::Shattering {
            self.phase = Phase::Shattering;
            self.step = SHATTERING.start;
            self.frame.reset();
        }
    }
}

/// Alive and not ours, as `combat`'s swing finds what it may hit.
type Hittable = (
    With<Health>,
    Without<Inanimate>,
    Without<Ours>,
    Without<Dead>,
    Without<Hidden>,
);

pub struct ShardPlugin;

impl Plugin for ShardPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load).add_systems(
            Update,
            (loose, fly, animate).chain().in_set(GameSet::Simulate),
        );
        #[cfg(feature = "net")]
        app.init_resource::<LastSeen>().add_systems(
            Update,
            (watch, shatter_watched)
                .chain()
                .before(animate)
                .in_set(GameSet::Simulate),
        );
    }
}

fn load(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut grids: ResMut<Assets<TextureAtlasLayout>>,
) {
    commands.insert_resource(ShardArt {
        shard: (
            assets.load(SHARD),
            grids.add(TextureAtlasLayout::from_grid(
                SHARD_CELL,
                SHATTERING.end as u32,
                1,
                None,
                None,
            )),
        ),
    });
}

/// Turned to its heading on screen, raised to chest height by its anchor --
/// a card with no parent stands its transform on the ground -- and drawn as
/// near the camera as something that high, so it passes over what it flies
/// in front of rather than into it.
fn drawn(art: &ShardArt, toward: Vec2, at: Vec2) -> impl Bundle {
    let (sheet, grid) = &art.shard;
    (
        Sprite {
            image: sheet.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: grid.clone(),
                index: LEAVING.start,
            }),
            ..default()
        },
        Anchor(Vec2::new(0.0, -CHEST / (SHARD_CELL.y as f32 * SHARD_SCALE))),
        crate::iso::Aloft(CHEST),
        crate::iso::Turns,
        Transform {
            translation: at.extend(0.0),
            rotation: heading(toward),
            scale: Vec3::splat(SHARD_SCALE),
        },
    )
}

/// The art points east; the iso view draws a world heading turned and
/// foreshortened, so the turn is the heading's on screen.
fn heading(toward: Vec2) -> Quat {
    Quat::from_rotation_z(crate::iso::on_screen(toward).to_angle())
}

fn loose(
    mut commands: Commands,
    art: Option<Res<ShardArt>>,
    mut castings: MessageReader<Woven>,
    standing: Query<&GlobalTransform>,
) {
    for woven in castings.read() {
        let Some(art) = art.as_deref() else {
            continue;
        };
        if !woven.spell.wielded() || !woven.spell.flies() || woven.toward == Vec2::ZERO {
            continue;
        }
        let Ok(from) = standing.get(woven.who) else {
            continue;
        };
        let began = from.translation().truncate();
        commands.spawn((
            Shard::loosed(woven.spell, woven.who, woven.toward, began),
            drawn(art, woven.toward, began),
        ));
    }
}

/// Only this client's own shards: a watched one is where the server says.
/// Measured at the ground under the shard against bodies' feet, as the
/// server measures it.
fn fly(
    time: Res<Time>,
    mut shards: Query<(&mut Shard, &mut Transform), Without<Watched>>,
    bodies: Query<(Entity, &GlobalTransform), Hittable>,
    mut blows: MessageWriter<Hurt>,
    mut frost: MessageWriter<Frost>,
) {
    for (mut shard, mut at) in &mut shards {
        if shard.phase != Phase::Flying {
            continue;
        }
        let was = at.translation.truncate();
        let travelled = (time.delta_secs() * shard.spell.speed()).min(shard.left);
        let now = was + shard.toward * travelled;
        at.translation = now.extend(at.translation.z);
        shard.left -= travelled;

        let girth = shard.spell.girth();
        let hit = bodies
            .iter()
            .filter(|(body, _)| *body != shard.from)
            .map(|(body, stands)| (body, stands.translation().truncate().distance(now)))
            .filter(|(_, away)| *away <= girth)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((body, _)) = hit {
            blows.write(Hurt {
                target: body,
                amount: shard.spell.rules().hurt(),
                from: Some(shard.from),
                guarded: true,
                soaked: true,
            });
            frost.write(Frost { at: now });
            shard.shatter();
            continue;
        }
        if rareicon_world::spells::breaks(shard.began, was, now) {
            frost.write(Frost { at: was });
            shard.shatter();
        } else if shard.left <= 0.0 {
            shard.shatter();
        }
    }
}

fn animate(
    mut commands: Commands,
    time: Res<Time>,
    mut shards: Query<(Entity, &mut Shard, &mut Sprite)>,
) {
    for (entity, mut shard, mut sprite) in &mut shards {
        if !shard.frame.tick(time.delta()).just_finished() {
            continue;
        }
        if shard.advance() {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = shard.step;
        }
    }
}

/// Somebody else's shard, which the server flies.
#[derive(Component)]
pub struct Watched;

/// Where a watched shard was first and last drawn, and which way it flew.
#[cfg(feature = "net")]
#[derive(Clone, Copy)]
struct Seen {
    first: Vec2,
    last: Vec2,
    toward: Vec2,
    spell: Spell,
}

#[cfg(feature = "net")]
impl Seen {
    /// The server takes a shard away where it broke or at its range; one
    /// taken short of its range broke on something. A tick's flight short,
    /// so one ending at its range on a late update is not taken for a hit.
    fn struck(&self) -> bool {
        let short = self.spell.reach() - self.spell.speed() / f32::from(mmorpg_net::TICK_HZ);
        self.first.distance(self.last) < short
    }
}

/// Every watched shard's [`Seen`], so the one the server takes away shatters
/// where it was rather than vanishing.
#[cfg(feature = "net")]
#[derive(Resource, Default)]
struct LastSeen(bevy::platform::collections::HashMap<Entity, Seen>);

#[cfg(feature = "net")]
fn watch(
    mut commands: Commands,
    art: Option<Res<ShardArt>>,
    arriving: Query<(Entity, &mmorpg_net::dim2::Thrown), Without<Watched>>,
    mut flying: Query<(Entity, &mmorpg_net::dim2::Position, &mut Transform, &Shard), With<Watched>>,
    mut seen: ResMut<LastSeen>,
) {
    let Some(art) = art.as_deref() else {
        return;
    };
    for (entity, thrown) in arriving.iter() {
        let Some(spell) = crate::actor::spell::WIELDED
            .into_iter()
            .find(|spell| spell.rules() == thrown.spell)
        else {
            continue;
        };
        commands.entity(entity).insert((
            Watched,
            Shard::loosed(spell, entity, thrown.toward, Vec2::ZERO),
            drawn(art, thrown.toward, Vec2::ZERO),
        ));
    }
    for (entity, at, mut drawn, shard) in &mut flying {
        let here = at.0.extend(drawn.translation.z);
        if drawn.translation != here {
            drawn.translation = here;
        }
        seen.0
            .entry(entity)
            .and_modify(|seen| seen.last = at.0)
            .or_insert(Seen {
                first: at.0,
                last: at.0,
                toward: shard.toward,
                spell: shard.spell,
            });
    }
}

#[cfg(feature = "net")]
fn shatter_watched(
    mut commands: Commands,
    art: Option<Res<ShardArt>>,
    mut gone: RemovedComponents<Watched>,
    mut seen: ResMut<LastSeen>,
    mut frost: MessageWriter<Frost>,
) {
    for entity in gone.read() {
        let Some(was) = seen.0.remove(&entity) else {
            continue;
        };
        if was.struck() {
            frost.write(Frost { at: was.last });
        }
        let Some(art) = art.as_deref() else {
            continue;
        };
        let mut shard = Shard::loosed(was.spell, entity, was.toward, was.first);
        shard.shatter();
        commands.spawn((shard, drawn(art, was.toward, was.last)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_is_cut_where_its_runs_meet() {
        assert_eq!(LEAVING.end, FLYING.start);
        assert_eq!(FLYING.end, SHATTERING.start);
        assert!(!FLYING.is_empty() && !SHATTERING.is_empty());
    }

    #[test]
    fn the_strip_is_as_long_as_its_runs_where_the_art_is() {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(SHARD);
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
            UVec2::new(SHARD_CELL.x * SHATTERING.end as u32, SHARD_CELL.y)
        );
    }

    /// A shard flown at `bodies` from the origin, and what it asked for.
    fn flown(bodies: &[Vec2]) -> (Vec<Hurt>, Vec<Frost>, Phase) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Hurt>()
            .add_message::<Frost>()
            .add_systems(Update, fly);
        let from = Vec2::new(8.0, 8.0);
        let caster = app.world_mut().spawn_empty().id();
        let shard = app
            .world_mut()
            .spawn((
                Shard::loosed(Spell::IceShard, caster, Vec2::X, from),
                Transform::from_translation(from.extend(0.0)),
            ))
            .id();
        for at in bodies {
            let at = from + *at;
            app.world_mut()
                .spawn((Health::new(6), GlobalTransform::from_xyz(at.x, at.y, 0.0)));
        }
        let mut blows = app.world().resource::<Messages<Hurt>>().get_cursor();
        let mut bursts = app.world().resource::<Messages<Frost>>().get_cursor();
        let (mut hurt, mut frost) = (Vec::new(), Vec::new());
        for _ in 0..90 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 60.0));
            app.update();
            hurt.extend(
                blows
                    .read(app.world().resource::<Messages<Hurt>>())
                    .copied(),
            );
            frost.extend(
                bursts
                    .read(app.world().resource::<Messages<Frost>>())
                    .copied(),
            );
        }
        let phase = app.world().get::<Shard>(shard).unwrap().phase;
        (hurt, frost, phase)
    }

    #[test]
    fn a_shard_that_strikes_a_body_bursts_where_it_broke() {
        let from = Vec2::new(8.0, 8.0);
        if rareicon_world::spells::breaks(from, from, Vec2::new(48.0, 8.0)) {
            return;
        }
        let (hurt, frost, phase) = flown(&[Vec2::new(40.0, 0.0)]);
        assert_eq!(hurt.len(), 1, "{} blows", hurt.len());
        assert_eq!(frost.len(), 1, "{} bursts", frost.len());
        assert_eq!(phase, Phase::Shattering);
    }

    #[test]
    fn a_shard_that_runs_out_of_range_only_shatters() {
        if rareicon_world::spells::breaks(
            Vec2::new(8.0, 8.0),
            Vec2::new(8.0, 8.0),
            Vec2::new(8.0 + Spell::IceShard.reach(), 8.0),
        ) {
            return;
        }
        let (hurt, frost, phase) = flown(&[]);
        assert!(hurt.is_empty());
        assert!(frost.is_empty(), "a shard that hit nothing burst");
        assert_eq!(phase, Phase::Shattering);
    }

    #[test]
    fn a_shard_loops_its_flight_and_shatters_once() {
        let mut shard = Shard::loosed(Spell::IceShard, Entity::PLACEHOLDER, Vec2::X, Vec2::ZERO);
        for _ in 0..100 {
            assert!(!shard.advance(), "a flying shard ended itself");
            assert!(shard.step < FLYING.end);
        }
        shard.shatter();
        let mut played = 0;
        while !shard.advance() {
            played += 1;
            assert!(SHATTERING.contains(&shard.step));
        }
        assert_eq!(played, SHATTERING.len() - 1);
    }

    #[test]
    fn a_shard_is_turned_to_its_heading_on_screen() {
        for toward in [Vec2::X, Vec2::Y, Vec2::new(-1.0, 1.0).normalize()] {
            let drawn = (heading(toward) * Vec3::X).truncate();
            let wanted = crate::iso::on_screen(toward).normalize();
            assert!((drawn - wanted).length() < 1e-4, "{toward} drawn {drawn}");
        }
    }

    #[test]
    fn a_shard_is_held_at_chest_height_rather_than_at_its_feet() {
        let anchor = -CHEST / (SHARD_CELL.y as f32 * SHARD_SCALE);
        let raised = -anchor * SHARD_CELL.y as f32 * SHARD_SCALE;
        assert!((raised - CHEST).abs() < 1e-3);
        assert!(raised < SHARD_CELL.y as f32, "a shard over its own head");
    }

    #[test]
    fn a_shard_is_in_the_air_long_enough_to_be_seen() {
        let seconds = Spell::IceShard.reach() / Spell::IceShard.speed();
        let frames = seconds / SHARD_SECONDS;
        assert!(frames >= FLYING.len() as f32, "{frames} frames of flight");
    }
}
