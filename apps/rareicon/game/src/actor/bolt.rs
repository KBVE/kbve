//! Thrown spells: an orb gathers in the hand, flies along a direction, and
//! fades where it stops, one 64px sheet per phase. Aimed at a direction rather
//! than an entity, so the range is something the player judges and a bolt can
//! miss. Which spells fly comes from the registry ([`flies`]).
//!
//! [`flies`]: crate::actor::spell::Spell::flies

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::GameSet;
use crate::actor::ailment::Envenom;
use crate::actor::player::OVERLAY_Z;
use crate::actor::spell::{Gathering, Spell, Woven};
use crate::actor::vitals::{Dead, Health};
use crate::input::Pointing;
use crate::scenery::flora::{FLORA_SORT, sort_z_at};

/// `drawn` may be less than `columns * rows`: running past the art blanks the
/// orb and reads as a fizzle. Checked against the files by
/// `every_sheet_is_drawn_as_far_as_it_says`.
pub(crate) struct Sheet {
    pub(crate) path: &'static str,
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    pub(crate) drawn: usize,
}

pub(crate) const FORMING: Sheet = Sheet {
    path: "effects/bolt-forming.png",
    columns: 4,
    rows: 3,
    drawn: 10,
};
pub(crate) const FLYING: Sheet = Sheet {
    path: "effects/bolt-flying.png",
    columns: 2,
    rows: 2,
    drawn: 4,
};
/// The ninth cell is empty.
pub(crate) const FADING: Sheet = Sheet {
    path: "effects/bolt-fading.png",
    columns: 3,
    rows: 3,
    drawn: 8,
};
pub(crate) const CELL: UVec2 = UVec2::splat(64);

/// The art faces west. Bolts are mirrored, never rotated, so the skull stays
/// upright like every other sprite; one thrown straight up flies sideways.
const DRAWN_TOWARD: Vec2 = Vec2::NEG_X;

/// Dead north or south keeps the drawn side rather than flipping on rounding.
fn mirrored(toward: Vec2) -> bool {
    toward.x * DRAWN_TOWARD.x < 0.0
}

/// World units per second; slow enough to see a miss.
const SPEED: f32 = 90.0;

/// Seconds per frame.
pub(crate) const FLYING_SECONDS: f32 = 0.08;
pub(crate) const FADING_SECONDS: f32 = 0.05;

/// Chest height, in hand. Half scale: a 64px orb beside a 32px character reads
/// as a boulder.
const IN_HAND: Vec3 = Vec3::new(0.0, 14.0, 0.0007);
pub(crate) const BOLT_SCALE: f32 = 0.5;

/// The hand's height, so it does not pass under birds.
pub(crate) const FLIGHT_HEIGHT: f32 = 14.0;

/// Nudge in front of the row it flies over, under one row ([`FLORA_SORT`]).
/// Bolts are root entities and must sort with [`sort_z_at`]: a small flat z
/// like a child's puts them under the grass.
const OVER_THE_ROW: f32 = FLORA_SORT * 0.45;

#[derive(Resource)]
struct BoltArt {
    forming: (Handle<Image>, Handle<TextureAtlasLayout>, usize),
    flying: (Handle<Image>, Handle<TextureAtlasLayout>, usize),
    fading: (Handle<Image>, Handle<TextureAtlasLayout>, usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// A child of the caster.
    Forming,
    Flying,
    /// Poisons nothing more.
    Fading,
}

#[derive(Component, Debug)]
struct Bolt {
    phase: Phase,
    spell: Spell,
    /// Cannot poison its own caster.
    from: Entity,
    toward: Vec2,
    left: f32,
    step: usize,
    frame: Timer,
    /// Tiles above the ground its caster stood when it was let go: a bolt
    /// off a tower's deck flies at the deck's height, over the heads of
    /// whatever is on the ground under it.
    up: f32,
}

#[derive(Component)]
struct Forming;

pub struct BoltPlugin;

impl Plugin for BoltPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (load_sheets, raise_aim))
            .add_systems(
                Update,
                (
                    // Before `ailment::envenom` so a hit's cloud shows the
                    // same frame the bolt stops.
                    (gather, launch, tidy, fly, strike, animate)
                        .chain()
                        .before(crate::actor::ailment::envenom)
                        .in_set(GameSet::Simulate),
                    aim.in_set(GameSet::Present),
                ),
            );
        #[cfg(feature = "net")]
        app.add_systems(Update, watch_thrown.in_set(GameSet::Simulate));
    }
}

/// Somebody else's bolt, which the server flies: drawn where it says it is.
#[cfg(feature = "net")]
#[derive(Component)]
struct Watched {
    step: usize,
    frame: Timer,
}

#[cfg(feature = "net")]
fn watch_thrown(
    mut commands: Commands,
    time: Res<Time>,
    art: Option<Res<BoltArt>>,
    arriving: Query<
        (Entity, &mmorpg_net::dim2::Thrown),
        (Without<Watched>, Without<crate::actor::shard::Watched>),
    >,
    mut flying: Query<(
        &mmorpg_net::dim2::Position,
        &mut Transform,
        &mut Sprite,
        &mut Watched,
    )>,
) {
    let Some(art) = art.as_deref() else {
        return;
    };
    let (sheet, grid, frames) = &art.flying;
    for (bolt, thrown) in arriving.iter() {
        // A wand's shard is `actor::shard`'s to draw.
        if thrown.spell.wielded() {
            continue;
        }
        commands.entity(bolt).insert((
            Watched {
                step: 0,
                frame: Timer::from_seconds(FLYING_SECONDS, TimerMode::Repeating),
            },
            Sprite {
                image: sheet.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: grid.clone(),
                    index: 0,
                }),
                flip_x: mirrored(thrown.toward),
                ..default()
            },
            Transform::from_scale(Vec3::splat(BOLT_SCALE)),
        ));
    }
    for (at, mut drawn, mut sprite, mut watched) in flying.iter_mut() {
        let up = at.0 + Vec2::new(0.0, FLIGHT_HEIGHT);
        drawn.translation = up.extend(depth(up.y));
        if watched.frame.tick(time.delta()).just_finished() {
            watched.step = (watched.step + 1) % (*frames).max(1);
        }
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = watched.step;
        }
    }
}

fn load_sheets(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut grids: ResMut<Assets<TextureAtlasLayout>>,
) {
    let mut cut = |sheet: Sheet| {
        (
            assets.load(sheet.path),
            grids.add(TextureAtlasLayout::from_grid(
                CELL,
                sheet.columns,
                sheet.rows,
                None,
                None,
            )),
            sheet.drawn,
        )
    };
    commands.insert_resource(BoltArt {
        forming: cut(FORMING),
        flying: cut(FLYING),
        fading: cut(FADING),
    });
}

/// Keyed off `Added<Gathering>` so casting need not know a bolt is drawn.
fn gather(
    mut commands: Commands,
    art: Option<Res<BoltArt>>,
    starting: Query<(Entity, &Gathering), Added<Gathering>>,
) {
    let Some(art) = art else {
        return;
    };
    for (who, gathering) in &starting {
        if !gathering.spell.flies() {
            continue;
        }
        // One frame per slice of the cast, held rather than looped, so the
        // orb finishes when the spell does.
        let held = gathering.spell.gathering() / art.forming.2.max(1) as f32;
        let orb = commands
            .spawn((
                Forming,
                Bolt {
                    phase: Phase::Forming,
                    spell: gathering.spell,
                    from: who,
                    toward: Vec2::ZERO,
                    left: 0.0,
                    step: 0,
                    frame: Timer::from_seconds(held, TimerMode::Repeating),
                    up: 0.0,
                },
                Sprite {
                    image: art.forming.0.clone(),
                    texture_atlas: Some(TextureAtlas {
                        layout: art.forming.1.clone(),
                        index: 0,
                    }),
                    ..default()
                },
                Transform::from_translation(IN_HAND).with_scale(Vec3::splat(BOLT_SCALE)),
                Visibility::Inherited,
            ))
            .id();
        commands.entity(who).add_child(orb);
    }
}

/// The orb is despawned, not reparented: a sprite changing parent mid-frame
/// draws once in the wrong place.
fn launch(
    mut commands: Commands,
    art: Option<Res<BoltArt>>,
    mut castings: MessageReader<Woven>,
    standing: Query<&GlobalTransform>,
) {
    for woven in castings.read() {
        let Some(art) = art.as_deref() else {
            continue;
        };
        if !woven.spell.flies() || woven.spell.wielded() || woven.toward == Vec2::ZERO {
            continue;
        }
        let Ok(from) = standing.get(woven.who) else {
            continue;
        };
        let at = from.translation().truncate() + Vec2::new(0.0, FLIGHT_HEIGHT);

        commands.spawn((
            Bolt {
                phase: Phase::Flying,
                spell: woven.spell,
                from: woven.who,
                toward: woven.toward,
                left: woven.spell.reach(),
                step: 0,
                frame: Timer::from_seconds(FLYING_SECONDS, TimerMode::Repeating),
                up: {
                    let at = from.translation().truncate();
                    let storey = rareicon_world::structures::storey_at(at);
                    rareicon_world::structures::elevation(at, storey, crate::iso::now())
                },
            },
            Sprite {
                image: art.flying.0.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: art.flying.1.clone(),
                    index: 0,
                }),
                flip_x: mirrored(woven.toward),
                ..default()
            },
            Transform::from_translation(at.extend(depth(at.y))).with_scale(Vec3::splat(BOLT_SCALE)),
        ));
    }
}

fn depth(world_y: f32) -> f32 {
    sort_z_at(world_y) + OVER_THE_ROW
}

/// Polls for the missing [`Gathering`] rather than reading [`Woven`]: a caster
/// killed mid-cast weaves nothing, which leaked orbs. Polling also needs no
/// ordering and catches despawned casters that `RemovedComponents` would miss.
fn tidy(
    mut commands: Commands,
    orbs: Query<(Entity, &Bolt), With<Forming>>,
    gathering: Query<(), With<Gathering>>,
) {
    for (orb, bolt) in &orbs {
        if gathering.get(bolt.from).is_err() {
            commands.entity(orb).despawn();
        }
    }
}

/// Re-sorted every frame: a bolt moving up the screen crosses rows.
fn fly(time: Res<Time>, mut bolts: Query<(&mut Bolt, &mut Transform)>) {
    let step = time.delta_secs() * SPEED;
    for (mut bolt, mut at) in &mut bolts {
        if bolt.phase != Phase::Flying {
            continue;
        }
        let travelled = step.min(bolt.left);
        at.translation += (bolt.toward * travelled).extend(0.0);
        at.translation.z = depth(at.translation.y);
        bolt.left -= travelled;
        if bolt.left <= 0.0 {
            bolt.phase = Phase::Fading;
        }
    }
}

/// Measured at the ground under the bolt against bodies' own positions, like
/// `combat::swing`, so a bolt drawn passing through a bird hits it.
fn strike(
    mut bolts: Query<(&mut Bolt, &Transform)>,
    bodies: Query<
        (
            Entity,
            &GlobalTransform,
            Option<&Dead>,
            Option<&InheritedVisibility>,
        ),
        (
            // A stone's pool is work left, not life (`vitals::Inanimate`).
            With<Health>,
            Without<crate::actor::vitals::Inanimate>,
        ),
    >,
    mut venoms: MessageWriter<Envenom>,
) {
    for (mut bolt, at) in &mut bolts {
        if bolt.phase != Phase::Flying {
            continue;
        }
        // Ground point under the bolt: measuring from flight height against
        // feet cost fourteen units and it missed nearly everything.
        let head = at.translation.truncate() - Vec2::Y * FLIGHT_HEIGHT;
        let girth = bolt.spell.girth();

        let hit = bodies
            .iter()
            // A buried worm is hidden, not despawned; pass over it.
            .filter(|(body, _, dead, seen)| {
                *body != bolt.from && dead.is_none() && seen.is_none_or(|seen| seen.get())
            })
            .map(|(body, stands, _, _)| (body, stands.translation().truncate()))
            .filter(|(_, stands)| stands.distance_squared(head) <= girth * girth)
            .filter(|(_, stands)| {
                let storey = rareicon_world::structures::storey_at(*stands);
                let rise =
                    (rareicon_world::structures::elevation(*stands, storey, crate::iso::now())
                        - bolt.up)
                        * crate::world::chunk::TILE_SIZE as f32;
                stands.distance(head).hypot(rise) <= girth
            })
            .min_by(|a, b| {
                a.1.distance_squared(head)
                    .total_cmp(&b.1.distance_squared(head))
            });

        let Some((body, _)) = hit else {
            continue;
        };
        venoms.write(Envenom {
            target: body,
            level: bolt.spell.power().max(0) as u8,
        });
        bolt.phase = Phase::Fading;
    }
}

/// A forming orb holds its last frame in case the cast runs long; a fading
/// one despawns at the end.
fn animate(
    mut commands: Commands,
    time: Res<Time>,
    art: Option<Res<BoltArt>>,
    mut bolts: Query<(Entity, &mut Bolt, &mut Sprite)>,
) {
    let Some(art) = art else {
        return;
    };
    for (entity, mut bolt, mut sprite) in &mut bolts {
        let (sheet, grid, frames) = match bolt.phase {
            Phase::Forming => &art.forming,
            Phase::Flying => &art.flying,
            Phase::Fading => &art.fading,
        };
        if sprite.image != *sheet {
            sprite.image = sheet.clone();
            bolt.step = 0;
            bolt.frame = Timer::from_seconds(FADING_SECONDS, TimerMode::Repeating);
            if let Some(atlas) = sprite.texture_atlas.as_mut() {
                atlas.layout = grid.clone();
            }
        }

        if bolt.frame.tick(time.delta()).just_finished() {
            let last = frames.saturating_sub(1);
            match (bolt.phase, bolt.step >= last) {
                (Phase::Fading, true) => {
                    commands.entity(entity).despawn();
                    continue;
                }
                (Phase::Forming, true) => {}
                _ => bolt.step = (bolt.step + 1) % (*frames).max(1),
            }
        }
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = bolt.step;
        }
    }
}

/// Faint aim guide; nine tiles is past what the eye can judge unaided.
const AIM_INK: Color = Color::srgba(0.48, 0.95, 0.45, 0.30);
const AIM_THICKNESS: f32 = 2.0;

/// On the overlay shelf, just under the focus marker, so a tree cannot hide it.
const AIM_Z: f32 = OVERLAY_Z;
const AIM_DOT_Z: f32 = OVERLAY_Z + 0.1;

const AIM_DOT: f32 = 5.0;

#[derive(Component)]
struct AimLine;

#[derive(Component)]
struct AimDot;

fn raise_aim(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let pixel = images.add(Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![255, 255, 255, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ));

    for (mark, size) in [
        (AimKind::Line, Vec2::new(1.0, AIM_THICKNESS)),
        (AimKind::Dot, Vec2::splat(AIM_DOT)),
    ] {
        let sprite = Sprite {
            image: pixel.clone(),
            color: AIM_INK,
            custom_size: Some(size),
            ..default()
        };
        let at = Transform::from_xyz(0.0, 0.0, AIM_Z);
        match mark {
            AimKind::Line => commands.spawn((AimLine, sprite, at, Visibility::Hidden)),
            AimKind::Dot => commands.spawn((AimDot, sprite, at, Visibility::Hidden)),
        };
    }
}

/// Local to [`raise_aim`].
enum AimKind {
    Line,
    Dot,
}

/// Clipped at the spell's reach: the cursor gives direction, this gives
/// distance. Hidden unless a flying spell is gathering.
fn aim(
    pointing: Res<Pointing>,
    casters: Query<(&Gathering, &GlobalTransform)>,
    mut line: Query<
        (&mut Transform, &mut Sprite, &mut Visibility),
        (With<AimLine>, Without<AimDot>),
    >,
    mut dot: Query<(&mut Transform, &mut Visibility), (With<AimDot>, Without<AimLine>)>,
) {
    let (Ok((at, mut drawn, mut showing)), Ok((mut dot_at, mut dot_showing))) =
        (line.single_mut(), dot.single_mut())
    else {
        return;
    };
    let mut at = at;

    // One player; per-caster once an NPC casts this.
    let aiming = casters
        .iter()
        .find(|(gathering, _)| gathering.spell.flies())
        .zip(pointing.0);

    // Nearly every frame is not aiming, and a written `Visibility` re-propagates.
    let Some(((gathering, from), cursor)) = aiming else {
        showing.set_if_neq(Visibility::Hidden);
        dot_showing.set_if_neq(Visibility::Hidden);
        return;
    };

    let start = from.translation().truncate() + Vec2::new(0.0, FLIGHT_HEIGHT);
    let toward = (cursor - start).normalize_or_zero();
    if toward == Vec2::ZERO {
        *showing = Visibility::Hidden;
        *dot_showing = Visibility::Hidden;
        return;
    }
    let length = start.distance(cursor).min(gathering.spell.reach());
    let end = start + toward * length;

    at.translation = ((start + end) / 2.0).extend(AIM_Z);
    at.rotation = Quat::from_rotation_z(toward.to_angle());
    drawn.custom_size = Some(Vec2::new(length, AIM_THICKNESS));
    *showing = Visibility::Visible;

    dot_at.translation = end.extend(AIM_DOT_Z);
    *dot_showing = Visibility::Visible;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bolt_reaches_as_far_as_its_row_says_and_no_further() {
        let reach = Spell::VenomBolt.reach();
        assert!(reach > 0.0, "the bolt goes nowhere");

        let seconds = reach / SPEED;
        assert!(
            (0.5..4.0).contains(&seconds),
            "a bolt is {seconds}s in the air, which is a different game"
        );
    }

    #[test]
    fn an_orb_does_not_outlive_the_cast_that_was_making_it() {
        let mut app = App::new();
        app.add_systems(Update, tidy);

        let casting = app
            .world_mut()
            .spawn(Gathering::of(Spell::VenomBolt, 3.0))
            .id();
        let kept = app.world_mut().spawn(orb_of(casting)).id();

        let stopped = app.world_mut().spawn_empty().id();
        let dropped = app.world_mut().spawn(orb_of(stopped)).id();
        let vanished = app.world_mut().spawn_empty().id();
        let orphan = app.world_mut().spawn(orb_of(vanished)).id();
        app.world_mut().entity_mut(vanished).despawn();

        app.update();

        assert!(app.world().get_entity(kept).is_ok(), "it took a live orb");
        assert!(
            app.world().get_entity(dropped).is_err(),
            "an orb outlived its cast"
        );
        assert!(
            app.world().get_entity(orphan).is_err(),
            "an orb outlived its caster"
        );
    }

    fn orb_of(who: Entity) -> impl Bundle {
        (
            Forming,
            Bolt {
                phase: Phase::Forming,
                spell: Spell::VenomBolt,
                from: who,
                toward: Vec2::ZERO,
                left: 0.0,
                step: 0,
                frame: Timer::from_seconds(1.0, TimerMode::Repeating),
                up: 0.0,
            },
        )
    }

    #[test]
    fn a_bolt_can_hit_something_it_is_flying_straight_at() {
        // Hits were once measured from flight height against feet, leaving a
        // window under half a tile.
        let girth = Spell::VenomBolt.girth();
        assert!(
            girth >= crate::world::chunk::TILE_SIZE as f32,
            "a bolt can only hit inside {girth} units, which is under a tile"
        );

        let was = (girth * girth - FLIGHT_HEIGHT * FLIGHT_HEIGHT)
            .max(0.0)
            .sqrt();
        assert!(girth > was, "the flight height is still eating the window");
    }

    #[test]
    fn a_bolt_is_fat_enough_to_aim_at_a_bird() {
        assert!(
            Spell::VenomBolt.girth() >= 8.0,
            "the bolt is {} wide, which is an eye test",
            Spell::VenomBolt.girth()
        );
        assert!(Spell::VenomBolt.girth() < Spell::VenomBolt.reach());
    }

    #[test]
    fn only_a_thrown_spell_is_thrown() {
        assert!(Spell::VenomBolt.flies());
        assert!(!Spell::HolyShield.flies(), "the blessing left the hand");
    }

    #[test]
    fn a_cast_takes_long_enough_to_aim_and_not_so_long_as_to_be_a_nap() {
        let waiting = Spell::VenomBolt.gathering();
        assert!(
            (1.0..6.0).contains(&waiting),
            "the bolt gathers for {waiting}s"
        );
        assert_eq!(
            Spell::HolyShield.gathering(),
            0.0,
            "the blessing no longer happens when it is asked for"
        );
    }

    #[test]
    fn a_bolt_in_the_air_is_drawn_above_what_it_flies_over() {
        // Bolt and aim line once had child-sized z on root entities and drew
        // under the grass.
        use crate::scenery::flora::{FLORA_Z, sort_z_at};

        let row = 120.0;
        assert!(
            depth(row) > sort_z_at(row),
            "a bolt sorts behind the row it is over"
        );
        assert!(depth(row) > FLORA_Z, "a bolt sorts under the plants");

        // Depth runs opposite the screen, so the row in front is the one below.
        let nearer = row - crate::world::chunk::TILE_SIZE as f32;
        assert!(
            depth(row) < sort_z_at(nearer),
            "a bolt over one row is drawn in front of the next one as well"
        );
    }

    #[test]
    fn the_aim_line_is_an_overlay_rather_than_a_thing_in_the_world() {
        use crate::scenery::flora::FLORA_Z;

        assert!(AIM_Z > FLORA_Z, "the aim line can hide behind a plant");
        assert!(AIM_DOT_Z > AIM_Z, "the dot is under its own line");
    }

    #[test]
    fn the_gathering_fills_the_whole_cast() {
        assert!(FORMING.drawn > 0, "the gathering sheet has no frames");
        let held = Spell::VenomBolt.gathering() / FORMING.drawn as f32;
        assert!(held > 0.0 && held < 1.0, "a frame is held {held}s");

        let shown = held * FORMING.drawn as f32;
        assert!(
            (shown - Spell::VenomBolt.gathering()).abs() < 0.001,
            "the orb is finished {}s before the spell is",
            Spell::VenomBolt.gathering() - shown
        );
    }

    #[test]
    fn every_sheet_is_drawn_as_far_as_it_says() {
        // Quiet when the art is absent: the packs are gitignored.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        if !root.is_dir() {
            return;
        }
        for sheet in [FORMING, FLYING, FADING] {
            let Ok(art) = image::open(root.join(sheet.path)) else {
                continue;
            };
            let art = art.to_rgba8();
            let cells = (sheet.columns * sheet.rows) as usize;
            assert!(
                sheet.drawn <= cells,
                "{} claims {} of {cells} cells",
                sheet.path,
                sheet.drawn
            );

            let inked = |cell: usize| -> bool {
                let column = cell as u32 % sheet.columns;
                let row = cell as u32 / sheet.columns;
                (0..CELL.y).any(|y| {
                    (0..CELL.x)
                        .any(|x| art.get_pixel(column * CELL.x + x, row * CELL.y + y).0[3] > 8)
                })
            };

            // Last claimed frame inked and the next blank pins the count.
            assert!(
                inked(sheet.drawn - 1),
                "{} runs to frame {}, which is blank",
                sheet.path,
                sheet.drawn - 1
            );
            if sheet.drawn < cells {
                assert!(
                    !inked(sheet.drawn),
                    "{} stops at {} but frame {} has art in it",
                    sheet.path,
                    sheet.drawn,
                    sheet.drawn
                );
            }
        }
    }

    #[test]
    fn a_bolt_thrown_the_other_way_is_mirrored_rather_than_turned_over() {
        assert!(!mirrored(DRAWN_TOWARD), "it flipped the way it is drawn");
        assert!(mirrored(-DRAWN_TOWARD), "it flew backwards");

        assert!(mirrored(Vec2::new(1.0, 1.0)));
        assert!(!mirrored(Vec2::new(-1.0, 1.0)));

        assert!(!mirrored(Vec2::Y), "a bolt thrown north flipped");
        assert!(!mirrored(Vec2::NEG_Y), "a bolt thrown south flipped");
    }
}
