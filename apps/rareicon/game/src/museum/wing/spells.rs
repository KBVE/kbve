//! Every spell's effect, looped.
//!
//! An effect is a strip of cells stepped at its module's pace, so each is
//! shown as the cells, pace and scale that module draws it with. Blood is a
//! stain field the ground's shader reads, so it is shown as a blow's splash
//! on a patch of lawn, laid again once it has faded.

use std::ops::Range;

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use rareicon_world::status::Blood;

use crate::actor::blood::{LaidRound, Stains};
use crate::actor::spell::{SPELLS, Spell};
use crate::actor::{ailment, blessing, bolt, frost, shard};
use crate::iso::ground::{Built, GroundMaterial, TILE_BYTES};
use crate::museum::{Exhibit, Hall, Shown, Wing, paced, plinth};
use crate::scenery::flora::sort_z_at;
use crate::scenery::portal;
use crate::world::Ground;
use crate::world::chunk::TILE_SIZE;

pub struct SpellsPlugin;

impl Plugin for SpellsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(crate::front::Way::Museum), raise)
            .add_systems(
                Update,
                (
                    play,
                    // In `Update`, as the ground wing's lawns are: a museum
                    // asked for at launch is entered before the ground is.
                    lay_the_lawn.run_if(resource_exists::<Ground>),
                    bleed.run_if(resource_exists::<Stains>),
                )
                    .run_if(crate::museum::open),
            );
    }
}

/// One clip of an effect: a run of a sheet's cells.
#[derive(Clone, Debug)]
struct Film {
    name: &'static str,
    path: &'static str,
    cell: UVec2,
    columns: u32,
    rows: u32,
    cells: Range<usize>,
    hold: f32,
    scale: f32,
}

/// How an effect stands on its plinth: raised to the height its module hangs
/// it at, or anchored where its module anchors it.
#[derive(Clone, Copy, Debug)]
enum Hung {
    Up(f32),
    At(fn() -> Anchor),
}

struct Effect {
    name: &'static str,
    slug: &'static str,
    films: Vec<Film>,
    hung: Hung,
}

/// The one bolt the forming is timed against: the first rune that flies.
fn thrown() -> Option<Spell> {
    SPELLS.into_iter().find(|spell| spell.flies())
}

fn bolt_film(name: &'static str, sheet: bolt::Sheet, hold: f32) -> Film {
    Film {
        name,
        path: sheet.path,
        cell: bolt::CELL,
        columns: sheet.columns,
        rows: sheet.rows,
        cells: 0..sheet.drawn,
        hold,
        scale: bolt::BOLT_SCALE,
    }
}

fn shard_film(name: &'static str, cells: Range<usize>) -> Film {
    Film {
        name,
        path: shard::SHARD,
        cell: shard::SHARD_CELL,
        columns: shard::SHATTERING.end as u32,
        rows: 1,
        cells,
        hold: shard::SHARD_SECONDS,
        scale: shard::SHARD_SCALE,
    }
}

fn poison_film(name: &'static str, burst: ailment::Burst) -> Film {
    Film {
        name,
        path: ailment::SHEET,
        cell: ailment::FRAME,
        columns: ailment::COLUMNS,
        rows: ailment::ROWS,
        cells: 0..ailment::MOTE_FRAMES,
        hold: burst.frame_seconds(),
        scale: burst.scale(),
    }
}

fn portal_film(name: &'static str, cells: Range<usize>) -> Film {
    Film {
        name,
        path: portal::SHEET,
        cell: portal::FRAME,
        columns: portal::FRAMES,
        rows: 1,
        hold: portal::hold(cells.start),
        cells,
        scale: 1.0,
    }
}

/// West to east. The sleep bubble comes after these: it is the body's, and
/// stands on a plinth by being put to sleep.
fn effects() -> Vec<Effect> {
    let forming = thrown().map_or(bolt::FLYING_SECONDS, |spell| {
        spell.gathering() / bolt::FORMING.drawn.max(1) as f32
    });
    vec![
        Effect {
            name: thrown().map_or("Bolt", Spell::name),
            slug: thrown().map_or("bolt", Spell::slug),
            films: vec![
                bolt_film("forming", bolt::FORMING, forming),
                bolt_film("flying", bolt::FLYING, bolt::FLYING_SECONDS),
                bolt_film("fading", bolt::FADING, bolt::FADING_SECONDS),
            ],
            hung: Hung::Up(bolt::FLIGHT_HEIGHT),
        },
        Effect {
            name: Spell::IceShard.name(),
            slug: Spell::IceShard.slug(),
            films: vec![
                shard_film("leaving", shard::LEAVING),
                shard_film("flying", shard::FLYING),
                shard_film("shattering", shard::SHATTERING),
            ],
            hung: Hung::Up(shard::CHEST),
        },
        Effect {
            name: Spell::HolyShield.name(),
            slug: Spell::HolyShield.slug(),
            films: vec![Film {
                name: "shining",
                path: blessing::SHEET,
                cell: blessing::FRAME,
                columns: blessing::COLUMNS,
                rows: blessing::ROWS,
                cells: 0..blessing::SHIELD_FRAMES,
                hold: blessing::SHIELD_SECONDS,
                scale: blessing::SHIELD_SCALE,
            }],
            hung: Hung::Up(blessing::OVER_HEAD),
        },
        Effect {
            name: "Frost Burst",
            slug: "frost",
            films: vec![Film {
                name: "burst",
                path: frost::BURST,
                cell: frost::CELL,
                columns: frost::FRAMES as u32,
                rows: 1,
                cells: 0..frost::FRAMES,
                hold: frost::SECONDS,
                scale: 1.0,
            }],
            hung: Hung::Up(shard::CHEST),
        },
        Effect {
            name: "Poison",
            slug: "venom",
            films: vec![
                poison_film("arriving", ailment::Burst::Arriving),
                poison_film("ticking", ailment::Burst::Ticking),
            ],
            hung: Hung::Up(ailment::OVER_HEAD),
        },
        Effect {
            name: "Portal",
            slug: "portal",
            films: vec![
                portal_film("shut", 0..portal::OPENING_FIRST),
                portal_film("opening", portal::OPENING_FIRST..portal::SWIRL_FIRST),
                portal_film("swirl", portal::SWIRL_FIRST..portal::FRAMES as usize),
            ],
            hung: Hung::At(portal::anchor_at_ground),
        },
    ]
}

/// One effect's films, and where in them it is.
#[derive(Component)]
struct Reel {
    films: Vec<(Film, Handle<Image>, Handle<TextureAtlasLayout>)>,
    hung: Hung,
    film: usize,
    step: usize,
    timer: Timer,
}

impl Reel {
    fn index(&self) -> usize {
        self.films[self.film].0.cells.start + self.step
    }

    fn anchor(&self) -> Anchor {
        let (film, _, _) = &self.films[self.film];
        match self.hung {
            Hung::At(anchor) => anchor(),
            Hung::Up(lift) => Anchor(Vec2::new(0.0, -lift / (film.cell.y as f32 * film.scale))),
        }
    }
}

fn raise(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut grids: ResMut<Assets<TextureAtlasLayout>>,
) {
    let effects = effects();
    let asleep = effects.len();
    for (n, effect) in effects.into_iter().enumerate() {
        let at = plinth(Wing::Spells, n);
        let films: Vec<_> = effect
            .films
            .into_iter()
            .map(|film| {
                let image = assets.load(film.path);
                let grid = grids.add(TextureAtlasLayout::from_grid(
                    film.cell,
                    film.columns,
                    film.rows,
                    None,
                    None,
                ));
                (film, image, grid)
            })
            .collect();
        let mut paths: Vec<&str> = films.iter().map(|(film, _, _)| film.path).collect();
        paths.dedup();
        let shown = Shown::turning(1, films.iter().map(|(film, _, _)| film.name));
        let reel = Reel {
            hung: effect.hung,
            film: 0,
            step: 0,
            timer: Timer::from_seconds(films[0].0.hold, TimerMode::Repeating),
            films,
        };
        let (film, image, grid) = &reel.films[0];
        let lifted = match reel.hung {
            Hung::Up(lift) => lift,
            Hung::At(_) => 0.0,
        };
        commands.spawn((
            Hall,
            Exhibit {
                wing: Wing::Spells,
                n,
                name: effect.name.to_string(),
                slug: effect.slug.to_string(),
                sheet: paths.join(", "),
            },
            shown,
            Sprite {
                image: image.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: grid.clone(),
                    index: reel.index(),
                }),
                ..default()
            },
            reel.anchor(),
            crate::iso::Aloft(lifted),
            Transform::from_translation(at.extend(sort_z_at(at.y)))
                .with_scale(Vec3::splat(film.scale)),
            reel,
        ));
    }

    let at = plinth(Wing::Spells, asleep);
    commands.spawn((
        Hall,
        Exhibit {
            wing: Wing::Spells,
            n: asleep,
            name: "Asleep".to_string(),
            slug: "dozing".to_string(),
            sheet: crate::actor::dozing::SHEET.to_string(),
        },
        // Its breath is the bubble's own; it has no clips to pick between.
        Shown::still(),
        crate::actor::dozing::Dozing::over(0.0),
        Transform::from_translation(at.extend(sort_z_at(at.y))),
        Visibility::Inherited,
    ));
}

/// Past the sleeper.
fn bloodied() -> usize {
    effects().len() + 1
}

/// Tiles across the lawn the splash is shown on: wider than a blow throws.
const LAWN: u32 = 5;

/// A share of a body's health: hard enough to throw drops round the splash.
const BLOW: f32 = 0.3;

/// Where on the blood's lawn, in tiles, the blow lands.
#[derive(Component)]
struct Spilt(Vec2);

/// The floor's grass under the splash, laid as the ground wing lays a
/// tileset's lawn, through the ground's own material, which reads the blood.
fn lay_the_lawn(
    mut commands: Commands,
    ground: Res<Ground>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut lawns: ResMut<Assets<GroundMaterial>>,
    laid: Query<(), With<Spilt>>,
) {
    if !laid.is_empty() {
        return;
    }
    let Some(floor) = ground.0.iter().min_by(|a, b| a.z.total_cmp(&b.z)) else {
        return;
    };
    let Some(grass) = images
        .get(&floor.tileset)
        .and_then(|image| image.data.as_deref())
        .and_then(|data| data.get(..TILE_BYTES))
    else {
        return;
    };
    let row = TILE_SIZE as usize * 4;
    let wide = (LAWN * TILE_SIZE) as usize;
    let mut pixels = Vec::with_capacity(wide * wide * 4);
    for y in 0..wide {
        let line = &grass[(y % TILE_SIZE as usize) * row..][..row];
        for _ in 0..LAWN {
            pixels.extend_from_slice(line);
        }
    }
    let texture = images.add(Image::new(
        Extent3d {
            width: wide as u32,
            height: wide as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ));

    let n = bloodied();
    let at = plinth(Wing::Spells, n) / TILE_SIZE as f32;
    let across = LAWN as f32;
    let low = at - Vec2::splat(across / 2.0);
    let h = crate::iso::ground_at(at);
    let corner = |x: f32, y: f32| crate::iso::scene(low + across * Vec2::new(x, y), h);
    let mut lawn = Built::default();
    lawn.quad(
        [
            corner(0.0, 0.0),
            corner(1.0, 0.0),
            corner(1.0, 1.0),
            corner(0.0, 1.0),
        ],
        Vec3::Y,
        [[1.0; 4]; 4],
    );
    lawn.uv
        .extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
    commands.spawn((
        Hall,
        Exhibit {
            wing: Wing::Spells,
            n,
            name: "Blood".to_string(),
            slug: "blood".to_string(),
            sheet: String::new(),
        },
        Shown::still(),
        Spilt(at),
        LaidRound(at),
        Mesh3d(meshes.add(lawn.mesh())),
        MeshMaterial3d(lawns.add(GroundMaterial::new(texture, 0.0, None))),
    ));
}

/// A blow's splash, and another once the last has faded.
fn bleed(time: Res<Time>, mut stains: ResMut<Stains>, spilt: Query<&Spilt>) {
    let now = time.elapsed_secs();
    for Spilt(at) in &spilt {
        if stains.faded_at(*at, now) {
            stains.wounded(*at, 0, BLOW, Blood::Red, (now * 1000.0) as u32, now);
        }
    }
}

/// Steps each reel through the film [`Shown`] picks, round and round.
fn play(
    time: Res<Time>,
    mut reels: Query<(
        &mut Reel,
        &mut Shown,
        &mut Sprite,
        &mut Anchor,
        &mut Transform,
    )>,
) {
    for (mut reel, mut shown, mut sprite, mut anchor, mut at) in &mut reels {
        if shown.clip != reel.film && shown.clip < reel.films.len() {
            reel.film = shown.clip;
            reel.step = 0;
            let (film, image, grid) = reel.films[reel.film].clone();
            reel.timer = Timer::from_seconds(film.hold, TimerMode::Repeating);
            sprite.image = image;
            sprite.texture_atlas = Some(TextureAtlas {
                layout: grid,
                index: film.cells.start,
            });
            at.scale = Vec3::splat(film.scale);
            *anchor = reel.anchor();
        }
        let hold = reel.films[reel.film].0.hold;
        let ran = paced(&mut shown, time.delta(), hold);
        if !reel.timer.tick(ran).just_finished() {
            continue;
        }
        let frames = reel.films[reel.film].0.cells.len().max(1);
        reel.step = (reel.step + 1) % frames;
        let index = reel.index();
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = index;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_film_stays_on_its_sheet_and_plays_something() {
        for effect in effects() {
            assert!(!effect.films.is_empty(), "{} has no films", effect.name);
            for film in effect.films {
                assert!(
                    !film.cells.is_empty(),
                    "{} {} is empty",
                    effect.name,
                    film.name
                );
                assert!(
                    film.cells.end <= (film.columns * film.rows) as usize,
                    "{} {} runs off its sheet",
                    effect.name,
                    film.name
                );
                assert!(film.hold > 0.0 && film.scale > 0.0);
            }
        }
    }

    #[test]
    fn the_bolt_is_shown_forming_flying_and_fading() {
        let bolt = &effects()[0];
        let names: Vec<&str> = bolt.films.iter().map(|film| film.name).collect();
        assert_eq!(names, ["forming", "flying", "fading"]);
    }

    #[test]
    fn a_faded_splash_is_laid_again() {
        // Dry ground near the spawn: a splash in a pond clouds it instead.
        let dry = (-40..=40)
            .flat_map(|y| (-40..=40).map(move |x| IVec2::new(x, y)))
            .find(|tile| {
                (-3..=3).all(|y| {
                    (-3..=3).all(|x| !crate::world::terrain::is_water(*tile + IVec2::new(x, y)))
                })
            })
            .expect("nothing dry near the spawn")
            .as_vec2()
            + 0.5;
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Stains>()
            .add_systems(Update, bleed);
        app.world_mut().spawn(Spilt(dry));
        let faded = |app: &App| {
            let now = app.world().resource::<Time>().elapsed_secs();
            app.world().resource::<Stains>().faded_at(dry, now)
        };
        assert!(faded(&app), "bare before the blow");
        app.update();
        assert!(!faded(&app), "no splash");
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(300));
        assert!(faded(&app), "it never faded");
        app.update();
        assert!(!faded(&app), "not laid again");
    }
}
