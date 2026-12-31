//! Footprints live as their own short-lived entities, not in
//! [`crate::world::terrain`]: terrain is a pure function of position so server
//! and client agree without sending it, and a print depends on who walked where.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::GameSet;
use crate::world::chunk::{TILE_SIZE, world_to_tile};

use crate::actor::memao::{self, MemaoAnim};
use crate::actor::minion::Minion;
use crate::actor::player::{Character, Gait, Player, Velocity};
use crate::world::terrain::{dirt_at, ground_tone, is_water};
use rareicon_world::structures::Storey;

/// Its own four rather than `memao::Facing`, because minions walk too and have
/// no rig facing; built from the direction of travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Facing {
    North,
    West,
    South,
    East,
}

/// Fallback stride, for a walker with no figure to ask.
const STRIDE: f32 = memao::STEPS_EVERY;

/// Pixels either side of the line of travel: the pack's feet span eight pixels
/// seen from the front. Measured on the ground, so the part of it that runs
/// away from the camera is foreshortened like everything else on this floor --
/// without that, a walk east or west put the print a stance above or below the
/// feet that made it.
pub const STANCE: f32 = 2.0;

/// Pixels ahead of the body a foot lands, measured on the side-on walk.
/// Without it the trail sits half a step behind the foot.
const LEAD: f32 = 4.5;

/// Seconds. At a walk this is roughly 590 pixels of trail, more than a screen
/// at default zoom; costs about thirty prints at a walk, eighty at a run.
const LIFETIME: f32 = 14.0;

/// Prints left on the ground at once, past which only the driven body leaves
/// one: an army's were two entities each and a third of everything it cost,
/// on ground so trodden that no one of them read as a print.
const KEPT: usize = 512;

/// Fraction of life at full strength before fading; fading from landing makes
/// the trail look erased rather than left.
const HOLD: f32 = 0.5;

const STRENGTH: f32 = 0.85;

/// Proportion of the local ground tone. Relative rather than a fixed palette
/// entry, so a print is readable on every shade of grass.
const DARKEN: f32 = 0.58;

/// Earth takes the sole's outline; grass only a scuff where the weight went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ground {
    Earth,
    Grass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Weight {
    Walking,
    Running,
}

impl Weight {
    fn strength(self) -> f32 {
        match self {
            Weight::Walking => 1.0,
            Weight::Running => 1.45,
        }
    }

    fn lifetime(self) -> f32 {
        match self {
            Weight::Walking => 1.0,
            Weight::Running => 1.35,
        }
    }
}

/// Above the ground's layers and below the player, whose z is in
/// [`crate::actor::player`].
pub const FOOTPRINT_Z: f32 = 1.0;

/// Pointing north, `#` where the foot touches. The step at the heel makes the
/// shape mirror to the other foot rather than repeat.
const SOLE: [&str; 4] = [
    ".#", // toes
    "##", // ball
    "##", //
    "#.", // heel
];

const SCUFF: [&str; 3] = [
    "..", //
    "##", //
    ".#", //
];

/// Quarter turns only: they are exact on a pixel grid.
const TURNS: usize = 4;

/// Pre-turned at startup because `Transform` rotation would resample the
/// pixels. Indexed by [`Facing`] order.
#[derive(Resource)]
struct PrintSprites {
    sole: [Handle<Image>; TURNS],
    scuff: [Handle<Image>; TURNS],
}

impl PrintSprites {
    fn get(&self, ground: Ground, facing: Facing) -> Handle<Image> {
        let set = match ground {
            Ground::Earth => &self.sole,
            Ground::Grass => &self.scuff,
        };
        set[facing as usize].clone()
    }
}

/// Per walker, attached on first sight so nothing that walks has to ask for
/// one at spawn.
#[derive(Component, Default)]
struct Trail {
    /// Distance since the last print, for the fallback path only.
    since_last: f32,
    /// Animation step last printed, so one footfall leaves one print however
    /// many frames it spans. Compared rather than accumulated so the trail
    /// cannot drift out of phase with the legs.
    printed: Option<u32>,
    right_foot: bool,
}

/// Colour is sampled once at landing; the ground under a print never changes.
#[derive(Component)]
pub(crate) struct Footprint {
    remaining: f32,
    /// Per print because a run's prints outlast a walk's.
    lifetime: f32,
    colour: [u8; 3],
    strength: f32,
}

pub struct FootprintsPlugin;

impl Plugin for FootprintsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, build_sprites)
            .add_systems(Update, (drop_prints, fade_prints).in_set(GameSet::Present));
    }
}

/// A quarter turn clockwise.
fn turn(shape: &[Vec<bool>]) -> Vec<Vec<bool>> {
    let height = shape.len();
    let width = shape[0].len();
    (0..width)
        .map(|x| (0..height).rev().map(|y| shape[y][x]).collect())
        .collect()
}

/// White so the sprite colour tints it to the ground.
fn shape_image(shape: &[Vec<bool>]) -> Image {
    let height = shape.len() as u32;
    let width = shape[0].len() as u32;
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for row in shape {
        for touched in row {
            data.extend_from_slice(&[255, 255, 255, if *touched { 255 } else { 0 }]);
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

fn build_sprites(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let parse = |rows: &[&str]| -> Vec<Vec<bool>> {
        rows.iter()
            .map(|row| row.chars().map(|c| c == '#').collect())
            .collect()
    };

    let mut turns_of = |rows: &[&str]| {
        let mut shape = parse(rows);
        // Facing order is north, west, south, east: each entry is another
        // quarter turn anticlockwise, which is three clockwise.
        std::array::from_fn(|index| {
            if index > 0 {
                for _ in 0..3 {
                    shape = turn(&shape);
                }
            }
            images.add(shape_image(&shape))
        })
    };

    commands.insert_resource(PrintSprites {
        sole: turns_of(&SOLE),
        scuff: turns_of(&SCUFF),
    });
}

/// Characters print on the frame their animation plants a foot; minions, with
/// no legs to ask, are paced out by [`STRIDE`].
fn drop_prints(
    mut commands: Commands,
    time: Res<Time>,
    sprites: Res<PrintSprites>,
    mut walkers: Query<
        (
            Entity,
            &Transform,
            &Velocity,
            Option<&MemaoAnim>,
            Option<&crate::actor::adventurer::Adventuring>,
            Option<&Gait>,
            Option<&mut Trail>,
            Option<&Storey>,
            Has<Player>,
        ),
        Or<(With<Character>, With<Minion>)>,
    >,
    left: Query<(), With<Footprint>>,
) {
    let crowded = left.iter().len() >= KEPT;
    for (who, transform, velocity, anim, eight_way, gait, trail, storey, driven) in &mut walkers {
        let Some(mut trail) = trail else {
            commands.entity(who).insert(Trail::default());
            continue;
        };
        // A print is laid on the terrain, so a body on a floor, a deck or a
        // ship above it left one on the ground beneath.
        if storey.is_some_and(|storey| *storey != Storey::GROUND) || (crowded && !driven) {
            continue;
        }

        let planted = match anim {
            Some(anim) if anim.planted() => {
                if trail.printed == Some(anim.step()) {
                    continue;
                }
                trail.printed = Some(anim.step());
                trail.right_foot = anim.step() % memao::STRIDE_FRAMES == memao::PLANTS[1];
                true
            }
            Some(_) => continue,
            None => match eight_way.map(|body| body.planted()) {
                Some(Some((step, right))) => {
                    if trail.printed == Some(step) {
                        continue;
                    }
                    trail.printed = Some(step);
                    trail.right_foot = right;
                    true
                }
                Some(None) => continue,
                None => false,
            },
        };
        let (stance, lead) = match eight_way {
            Some(_) => (
                crate::actor::adventurer::STANCE,
                crate::actor::adventurer::LEAD,
            ),
            None => (STANCE, LEAD),
        };

        let travelled = velocity.0.length() * time.delta_secs();
        if travelled <= 0.0 {
            // The tally is kept, so stopping and starting does not restart
            // mid-stride.
            continue;
        }

        if !planted {
            trail.since_last += travelled;
            if trail.since_last < STRIDE {
                continue;
            }
            // One print per call even if a long frame covered two strides: the
            // second would land on the first as one smudge.
            trail.since_last -= STRIDE;
            trail.right_foot = !trail.right_foot;
        }

        let along = velocity.0.normalize_or_zero();
        let across = Vec2::new(-along.y, along.x) * if trail.right_foot { stance } else { -stance };
        let lead = along * if planted { lead } else { 0.0 };
        let at = transform.translation.truncate() + across + lead;

        // Nothing is left on water. What walking through a pond leaves is a
        // ring on it, which `world::ripple` lays on the same stride.
        if is_water(world_to_tile(at)) {
            continue;
        }

        let ground = ground_at(at);
        let colour = surface_colour(at);
        let facing = facing_of(along);
        let weight = match gait {
            Some(Gait::Run) => Weight::Running,
            _ => Weight::Walking,
        };

        let strength = (STRENGTH * weight.strength()).min(1.0);
        commands.spawn((
            Footprint {
                remaining: LIFETIME * weight.lifetime(),
                lifetime: LIFETIME * weight.lifetime(),
                colour,
                strength,
            },
            Sprite {
                image: sprites.get(ground, facing),
                color: tint(colour, strength),
                // The other foot is the shape mirrored, across x when walking
                // north/south and across y when walking east/west.
                flip_x: trail.right_foot && matches!(facing, Facing::North | Facing::South),
                flip_y: trail.right_foot && matches!(facing, Facing::East | Facing::West),
                ..default()
            },
            Transform::from_translation(at.extend(FOOTPRINT_Z)),
        ));
    }
}

fn fade_prints(
    mut commands: Commands,
    time: Res<Time>,
    mut prints: Query<(Entity, &mut Footprint, &mut Sprite)>,
) {
    for (entity, mut print, mut sprite) in &mut prints {
        print.remaining -= time.delta_secs();
        if print.remaining <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }

        // Unchanged for the first half of its life; a written sprite has its bounds recomputed.
        let color = tint(
            print.colour,
            print.strength * fade(print.remaining, print.lifetime),
        );
        if sprite.color != color {
            sprite.color = color;
        }
    }
}

fn fade(remaining: f32, lifetime: f32) -> f32 {
    let elapsed = lifetime - remaining;
    let held = lifetime * HOLD;
    if elapsed <= held {
        return 1.0;
    }
    ((lifetime - elapsed) / (lifetime - held)).clamp(0.0, 1.0)
}

fn ground_at(at: Vec2) -> Ground {
    let tile = IVec2::new(
        (at.x / TILE_SIZE as f32).floor() as i32,
        (at.y / TILE_SIZE as f32).floor() as i32,
    );

    if dirt_at(tile).is_some() {
        Ground::Earth
    } else {
        Ground::Grass
    }
}

fn surface_colour(at: Vec2) -> [u8; 3] {
    let tile = IVec2::new(
        (at.x / TILE_SIZE as f32).floor() as i32,
        (at.y / TILE_SIZE as f32).floor() as i32,
    );
    ground_tone(tile).map(|channel| (channel as f32 * DARKEN) as u8)
}

/// A diagonal picks the stronger component, matching how the character picks
/// its facing.
fn facing_of(along: Vec2) -> Facing {
    if along.x.abs() >= along.y.abs() {
        if along.x < 0.0 {
            Facing::West
        } else {
            Facing::East
        }
    } else if along.y > 0.0 {
        Facing::North
    } else {
        Facing::South
    }
}

fn tint(rgb: [u8; 3], strength: f32) -> Color {
    // In the steps its card shows: written any finer, every fading print in
    // a battle was dealt again most frames for a change nobody could see.
    let alpha = crate::iso::cards::faded((strength * 255.0) as u8);
    Color::srgba_u8(rgb[0], rgb[1], rgb[2], alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::PALETTE;

    #[test]
    fn a_print_is_readable_against_whatever_it_lands_in() {
        let mut checked = 0;
        for x in -40..40 {
            for y in -40..40 {
                let at = Vec2::new(x as f32 * TILE_SIZE as f32, y as f32 * TILE_SIZE as f32);
                let ground = ground_tone(IVec2::new(x, y));
                let print = surface_colour(at);
                for channel in 0..3 {
                    assert!(
                        print[channel] < ground[channel],
                        "print {print:?} is not darker than ground {ground:?} at ({x}, {y})"
                    );
                }
                checked += 1;
            }
        }
        assert!(checked > 0, "the sample covered no ground");
    }

    #[test]
    fn a_print_keeps_the_hue_of_the_ground_it_is_in() {
        for x in -40..40 {
            for y in -40..40 {
                let at = Vec2::new(x as f32 * TILE_SIZE as f32, y as f32 * TILE_SIZE as f32);
                let ground = ground_tone(IVec2::new(x, y));
                let print = surface_colour(at);
                let order = |c: [u8; 3]| (c[0] > c[1], c[1] > c[2], c[0] > c[2]);
                assert_eq!(order(print), order(ground), "hue drifted at ({x}, {y})");
            }
        }
    }

    #[test]
    fn a_print_holds_before_it_fades() {
        assert_eq!(fade(LIFETIME, LIFETIME), 1.0);
        // Not the boundary itself: it lands on either side of a rounding error.
        assert_eq!(fade(LIFETIME * (1.0 - HOLD) + 0.01, LIFETIME), 1.0);
        assert!(fade(LIFETIME * (1.0 - HOLD) - 0.01, LIFETIME) < 1.0);
    }

    #[test]
    fn a_print_is_gone_by_the_end_of_its_life() {
        // A print still visible when despawned would blink out rather than fade.
        assert!(
            fade(0.01, LIFETIME) < 0.05,
            "still {} at the end",
            fade(0.01, LIFETIME)
        );
        assert_eq!(fade(0.0, LIFETIME), 0.0);
    }

    #[test]
    fn fading_never_brightens() {
        // The curve is walked from remaining life rather than elapsed, which is
        // easy to get inverted.
        let mut previous = 1.0;
        for step in 0..=100 {
            let remaining = LIFETIME * (1.0 - step as f32 / 100.0);
            let now = fade(remaining, LIFETIME);
            assert!(now <= previous, "brightened at {remaining}");
            previous = now;
        }
    }

    #[test]
    fn a_print_only_thins_as_it_fades() {
        let full = tint(PALETTE[0], STRENGTH);
        let faint = tint(PALETTE[0], STRENGTH * 0.2);
        assert_eq!(full.to_srgba().to_vec3(), faint.to_srgba().to_vec3());
        assert!(faint.alpha() < full.alpha());
    }

    /// A stride far wider than a tile would step over narrow features and never
    /// sample their colour.
    #[test]
    fn a_stride_stays_close_enough_to_sample_the_ground_it_crosses() {
        // A run covers the same stride faster rather than wider.
        let longest = crate::actor::memao::STEPS_EVERY;
        assert!(
            longest < 4.0 * TILE_SIZE as f32,
            "a run stride of {longest} skips tiles"
        );
    }

    /// An ally walking an upper floor or a deck leaves nothing on the
    /// ground under it; one on the ground still does.
    #[test]
    fn only_a_body_on_the_ground_prints_it() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Image>>()
            .add_systems(Startup, build_sprites)
            .add_systems(Update, drop_prints);
        let walker = |storey: Storey| {
            (
                Character,
                Transform::from_xyz(8.0, 8.0, 0.0),
                Velocity(Vec2::new(40.0, 0.0)),
                Trail {
                    since_last: STRIDE,
                    ..default()
                },
                storey,
            )
        };
        app.world_mut().spawn(walker(Storey::GROUND));
        app.world_mut().spawn(walker(Storey(1)));
        app.world_mut().spawn(walker(Storey::ABOARD));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(50));
        app.update();
        let prints = app
            .world_mut()
            .query::<&Footprint>()
            .iter(app.world())
            .count();
        assert_eq!(prints, 1, "a body off the ground left a print on it");
    }

    #[test]
    fn the_print_stays_under_the_player_and_over_the_ground() {
        const {
            assert!(FOOTPRINT_Z > 0.5);
            assert!(FOOTPRINT_Z < crate::scenery::flora::FLORA_Z);
        }
    }
}
