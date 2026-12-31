//! Which chunks are in play, and the ground's layers; what covers a tile is
//! [`terrain`], so authored zones can replace the generator without touching
//! the streamer. The ground is a stack of overlay layers, which `iso::ground`
//! composites into one texture a chunk: a single tileset of every material
//! combination grows as N^4.

pub mod calendar;
pub mod chunk;
pub mod cliffs;
pub mod clock;
pub mod clouds;
pub mod daylight;
pub mod doors;
pub mod estate;
pub mod forge;
pub mod levels;
pub mod ready;
pub mod reflect;
pub(crate) mod ring;
pub mod ripple;
pub mod route;
pub mod scatter;
pub mod stairs;
pub mod stonework;
pub mod terrain;
pub mod tileset;
pub mod towns;
pub mod wade;
pub mod water;

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::sprite_render::AlphaMode2d;

use crate::GameSet;
use crate::actor::player::Player;
use crate::world::chunk::ChunkCoord;
use crate::world::ring::{Footprint, Ring};
use crate::world::terrain::{
    DETAIL_VARIANTS, DIRT_CRACK, DIRT_CRUST, DIRT_CRUST_LIP, DIRT_DAMP, DIRT_DAMP_SHALLOW,
    DIRT_PALETTE, DIRT_PEBBLE, DIRT_PEBBLE_SHADOW, DIRT_PIT, DIRT_RELIEF_LIP, DIRT_SHADOW,
    DIRT_SHADOW_LIP, DRY_GRASS, DRY_GRASS_TIP, MOSS, MOSS_LIP, PALETTE, SCATTER_DENSITY,
    SCATTER_REACH, SLAB, dirt_at, dirt_damp_at, dirt_detail_at, dirt_edge_at, dirt_light_at,
    dirt_mid_at, dry_grass_at, dry_grass_light_at, road_at, tile_at,
};
use crate::world::tileset::{DetailColours, Verge};

/// Chebyshev radius in chunks; covers 1280x720 with a chunk to spare.
pub(crate) const LOAD_RADIUS: i32 = 2;

/// In 2D, z is a draw-order index, not height; the stack stays below the
/// player's z in [`crate::actor::player`].
const GROUND_Z: f32 = 0.0;

/// Sized so the whole stack still clears the water's z, which sits just above it.
const LAYER_STEP: f32 = 0.008;

/// The last layer's z, which anything on the ground must clear.
pub const GROUND_TOP: f32 = GROUND_Z + 19.0 * LAYER_STEP;

fn ground_z(depth: usize) -> f32 {
    GROUND_Z + depth as f32 * LAYER_STEP
}

pub(crate) struct GroundLayer {
    /// As the museum labels it: a `docs/tiledb` row where the layer is one.
    pub(crate) name: &'static str,
    pub(crate) tileset: Handle<Image>,
    pub(crate) tiles: fn(IVec2) -> Option<u16>,
    /// Per layer, not by list position, since flowers sit above the stack.
    pub(crate) z: f32,
    /// Cutout, not blend: a half-covered pixel would invent an off-palette colour.
    pub(crate) alpha: AlphaMode2d,
}

#[derive(Resource)]
pub(crate) struct Ground(pub(crate) Vec<GroundLayer>);

/// The chunks round the player: what the ground, the grass and the cliffs are
/// built for.
#[derive(Resource, Default)]
pub(crate) struct LoadedChunks(pub(crate) HashSet<ChunkCoord>);

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        // The realm's water is worked out as a whole before any of its ground
        // is laid: on a worker, and only once.
        bevy_tasker::spawn(async {
            rareicon_world::drainage::realm_waiting();
        })
        .detach();
        // And the estate the rows lay out, so the frame that first wants it
        // finds it rather than laying it out or waiting on whoever is.
        bevy_tasker::spawn(async {
            rareicon_world::estate::current();
        })
        .detach();
        bevy_tasker::spawn(async {
            rareicon_world::structures::raise_houses();
        })
        .detach();
        // And the routes the ships fly, before the first is launched.
        rareicon_world::warm::ROUTES.want();
        bevy_tasker::spawn(async {
            rareicon_world::warm::routes();
        })
        .detach();
        bevy_tasker::spawn(async {
            rareicon_world::warm::hails();
        })
        .detach();
        app.add_plugins((
            levels::LevelsPlugin,
            ready::ReadyPlugin,
            towns::TownsPlugin,
            estate::EstatePlugin,
            doors::DoorsPlugin,
        ))
        .init_resource::<LoadedChunks>()
        .init_resource::<Watched>()
        .add_systems(Startup, build_ground)
        // Online the server has none to send: both ends spawn them from
        // the rows. Hosting, the server's copy finds them already there.
        .add_systems(Startup, rareicon_world::settlement::spawn)
        .add_systems(Startup, rareicon_world::structures::spawn)
        .add_systems(
            Update,
            (stream_chunks, route::land_routes).in_set(GameSet::Streaming),
        )
        .add_systems(Update, ground_built.run_if(ground_ready));
        #[cfg(target_arch = "wasm32")]
        app.add_systems(Update, ground_overdue.run_if(not(ground_ready)));
        // Hosting, the server has added it already, and one is enough.
        if !app.is_plugin_added::<rareicon_world::access::AccessPlugin>() {
            app.add_plugins(rareicon_world::access::AccessPlugin);
        }
        // The great doors, followed at every end; alone this end raises them
        // and swings them (see `actor::fauna::dragon`), online the server does.
        if !app.is_plugin_added::<rareicon_world::great_doors::GreatDoorsPlugin>() {
            app.add_plugins(rareicon_world::great_doors::GreatDoorsPlugin);
        }
        app.add_systems(
            Startup,
            rareicon_world::great_doors::raise.run_if(not(resource_exists::<crate::net::Online>)),
        );
    }
}

/// Whether the realm's drainage is built, so its ground can be asked after:
/// nothing that walks, draws or streams runs before.
pub(crate) fn ground_ready() -> bool {
    rareicon_world::drainage::built().is_some()
}

/// Seconds a browser's frames go without the ground before one builds it.
#[cfg(target_arch = "wasm32")]
const GROUND_OVERDUE: f32 = 20.0;

/// The pool's build is one job, and a job lost there -- a worker that trapped
/// on it, a wake that never came -- was a cover that never lifted, since
/// nothing on a browser's frame asks for the ground any more. A page cannot
/// wait, so past [`GROUND_OVERDUE`] the frame builds it after all, raced.
#[cfg(target_arch = "wasm32")]
fn ground_overdue(mut since: Local<Option<bevy::platform::time::Instant>>) {
    let since = since.get_or_insert_with(bevy::platform::time::Instant::now);
    if since.elapsed().as_secs_f32() < GROUND_OVERDUE {
        return;
    }
    warn!(
        "the realm's drainage was not built {GROUND_OVERDUE}s in, so the frame builds it; \
         the pool's jobs pushed, popped, finished: {:?}",
        pool_counters()
    );
    rareicon_world::drainage::realm();
}

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
fn pool_counters() -> (usize, usize, usize) {
    bevy_tasker::counters()
}

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
fn pool_counters() -> (usize, usize, usize) {
    (0, 0, 0)
}

/// Says once how the realm's drainage came to be built: a frame that built it
/// or waited on it hitched for it.
fn ground_built(mut said: Local<bool>) {
    if std::mem::replace(&mut *said, true) {
        return;
    }
    match rareicon_world::drainage::builds() {
        (1, false) => info!("the realm's drainage is built"),
        (builds, frame) => {
            warn!("the realm's drainage was built {builds} times, waited on by a frame: {frame}")
        }
    }
}

/// Synchronous: tilesets are generated, so handles are ready on return.
fn build_ground(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let layers = vec![
        // Opaque floor; nothing below it is visible.
        GroundLayer {
            name: "grass",
            tileset: tileset::build_grass(&mut images),
            tiles: |tile| Some(tile_at(tile)),
            alpha: AlphaMode2d::Opaque,
            z: ground_z(0),
        },
        // Below the earth, because earth covers grass.
        GroundLayer {
            name: "dry-grass",
            tileset: tileset::build_overlay(&mut images, DRY_GRASS),
            tiles: dry_grass_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(1),
        },
        // On the grass's tone field, so dry patches keep the same texture.
        GroundLayer {
            name: "dry-grass-tip",
            tileset: tileset::build_overlay(&mut images, DRY_GRASS_TIP),
            tiles: dry_grass_light_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(2),
        },
        // Each shade requires bare earth at the same corner and reads one
        // field at a rising mark, so the three nest.
        GroundLayer {
            name: "bare-earth",
            tileset: tileset::build_overlay(&mut images, DIRT_PALETTE[0]),
            tiles: dirt_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(3),
        },
        GroundLayer {
            name: "bare-earth-mid",
            tileset: tileset::build_overlay(&mut images, DIRT_PALETTE[1]),
            tiles: dirt_mid_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(4),
        },
        GroundLayer {
            name: "bare-earth-light",
            tileset: tileset::build_overlay(&mut images, DIRT_PALETTE[2]),
            tiles: dirt_light_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(5),
        },
        // Steps between earth shades; above all three so neither paints over
        // the other's step.
        GroundLayer {
            name: "earth-steps",
            tileset: tileset::build_relief(
                &mut images,
                DIRT_PALETTE[2],
                DIRT_PEBBLE_SHADOW,
                DIRT_RELIEF_LIP,
            ),
            tiles: dirt_mid_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(6),
        },
        GroundLayer {
            name: "pebble-steps",
            tileset: tileset::build_relief(&mut images, DIRT_PEBBLE, DIRT_PIT, DIRT_RELIEF_LIP),
            tiles: dirt_light_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(7),
        },
        // Above dry-ground shades, below the detail so the hollow isn't one
        // flat hole.
        GroundLayer {
            name: "hollow",
            tileset: tileset::build_overlay(&mut images, DIRT_DAMP),
            tiles: dirt_damp_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(8),
        },
        // The only overlay with tile variants: interior tiles share one corner
        // mask, so one version would stamp identical stones across a patch.
        GroundLayer {
            name: "earth-detail",
            tileset: tileset::build_detail(
                &mut images,
                DetailColours {
                    crack: DIRT_CRACK,
                    pebble: DIRT_PEBBLE,
                    pebble_shadow: DIRT_PEBBLE_SHADOW,
                    pit: DIRT_PIT,
                    damp: DIRT_DAMP,
                },
                DETAIL_VARIANTS,
            ),
            tiles: dirt_detail_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(9),
        },
        // Above the detail so grit doesn't break up the ring.
        GroundLayer {
            name: "hollow-crust",
            tileset: tileset::build_relief(
                &mut images,
                DIRT_DAMP_SHALLOW,
                DIRT_CRUST,
                DIRT_CRUST_LIP,
            ),
            tiles: dirt_damp_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(10),
        },
        // Shadow, moss and scatter share a mask and never overlap, so one
        // tileset and draw call.
        GroundLayer {
            name: "verge",
            tileset: tileset::build_verge(
                &mut images,
                Verge {
                    shadow: DIRT_SHADOW,
                    shadow_lip: DIRT_SHADOW_LIP,
                    moss: MOSS,
                    moss_lip: MOSS_LIP,
                    worn: DIRT_PALETTE[0],
                    worn_tip: DIRT_PALETTE[1],
                    tuft: PALETTE[0],
                    tuft_tip: PALETTE[1],
                    reach: SCATTER_REACH,
                    density: SCATTER_DENSITY,
                },
            ),
            tiles: dirt_edge_at,
            alpha: AlphaMode2d::Mask(0.5),
            z: ground_z(11),
        },
        // A road, over whatever ground it crosses, which shows where a slab is broken or gone,
        // and under anything the rock does.
        GroundLayer {
            name: "road",
            tileset: tileset::build_slabs(&mut images, SLAB),
            tiles: road_at,
            // Blended rather than cut, for the soft shadow a raised slab throws.
            alpha: AlphaMode2d::Blend,
            z: ground_z(12),
        },
        // No tilemap layer for the pond itself: the surface is one shaded quad
        // in `water`, drawn over whatever the bank left as its bed, and the
        // shallows are thin enough to show it. A teal overlay under them only
        // hid the sand, and its foam relief, cut on the tile lattice, showed
        // through the water as a band of square teeth.
    ];

    commands.insert_resource(Ground(layers));
}

/// Where the world is laid round while nobody stands in it: the start menu's
/// flyover, so what play opens on is built while the player chooses.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct Watched(pub Option<Vec2>);

/// What the primary window draws of the ground while it is zoomed under the
/// least stop; `None` at a whole stop.
pub(crate) fn under_view(
    zoom: Option<&crate::actor::camera::PixelZoom>,
    windows: &Query<&Window, With<bevy::window::PrimaryWindow>>,
) -> Option<Footprint> {
    let drawn = zoom?.drawn();
    let window = windows.single().ok().filter(|_| drawn < 1.0)?;
    let size = Vec2::new(window.width(), window.height());
    Some(Footprint::of(size, drawn))
}

/// The ground's ring: a chunk to spare round what is drawn.
fn ground_ring(view: Option<Footprint>) -> Ring {
    Ring {
        radius: LOAD_RADIUS,
        view,
        spare: 1,
    }
}

#[allow(clippy::too_many_arguments)]
fn stream_chunks(
    mut loaded: ResMut<LoadedChunks>,
    mut was: Local<Option<(ChunkCoord, Ring)>>,
    zoom: Option<Res<crate::actor::camera::PixelZoom>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    player: Query<&Transform, With<Player>>,
    watched: Option<Res<Watched>>,
    pan: Res<crate::actor::camera::Pan>,
    way: Option<Res<State<crate::front::Way>>>,
) {
    if way.is_some_and(|way| *way.get() == crate::front::Way::Museum) {
        // Forgotten, so the ring is laid again on the way back to the menu
        // even where it stood before.
        *was = None;
        if !loaded.0.is_empty() {
            loaded.0.clear();
        }
        return;
    }
    let Some(at) = player
        .single()
        .ok()
        .map(|player| player.translation.truncate() + pan.0)
        .or(watched.and_then(|watched| watched.0))
    else {
        return;
    };
    let center = ChunkCoord::from_world(at);
    let ring = ground_ring(under_view(zoom.as_deref(), &windows));
    // Written only on a crossing, so the streamers reading it can tell.
    if *was == Some((center, ring)) {
        return;
    }
    *was = Some((center, ring));
    loaded.0.retain(|coord| ring.holds(center, *coord));
    loaded.0.extend(ring.round(center));
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::actor::camera::Pan;
    use crate::world::chunk::CHUNK_TILES;
    use crate::world::ring::tests::{WINDOWS, seen};

    #[test]
    fn a_view_zoomed_under_the_least_stop_is_laid_to_its_corners() {
        for window in WINDOWS {
            for drawn in [0.5, 0.25] {
                let ring = ground_ring(Some(Footprint::of(window, drawn)));
                for chunk in seen(window, drawn) {
                    assert!(
                        ring.holds(ChunkCoord(IVec2::ZERO), chunk),
                        "{chunk:?} is bare: {window} at {drawn}"
                    );
                }
            }
        }
    }

    fn laid_with(pan: Vec2) -> App {
        let mut app = App::new();
        app.init_resource::<LoadedChunks>()
            .insert_resource(Pan(pan))
            .add_systems(Update, stream_chunks);
        app.world_mut().spawn((Transform::default(), Player));
        app.update();
        app
    }

    #[test]
    fn the_ground_is_laid_round_the_view() {
        let pan = Vec2::X * 4096.0;
        let app = laid_with(pan);
        let loaded = &app.world().resource::<LoadedChunks>().0;
        assert!(loaded.contains(&ChunkCoord::from_world(pan)));
        assert!(!loaded.contains(&ChunkCoord::from_world(Vec2::ZERO)));
    }

    /// Nobody pans outside a war, and there it stays round the body.
    #[test]
    fn the_museum_lays_no_ground_and_the_menu_lays_it_again() {
        use crate::front::Way;
        let mut app = laid_with(Vec2::ZERO);
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(Way::Museum);
        app.update();
        assert!(app.world().resource::<LoadedChunks>().0.is_empty());
        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Choosing);
        app.update();
        app.update();
        assert!(!app.world().resource::<LoadedChunks>().0.is_empty());
    }

    #[test]
    fn with_no_pan_the_ground_is_laid_round_the_body() {
        let app = laid_with(Vec2::ZERO);
        let loaded = &app.world().resource::<LoadedChunks>().0;
        assert!(loaded.contains(&ChunkCoord::from_world(Vec2::ZERO)));
    }

    /// A layer's answer for every tile of a chunk.
    fn build_chunk(coord: ChunkCoord, tiles: fn(IVec2) -> Option<u16>) -> Vec<Option<u16>> {
        let origin = coord.origin_tile();
        (0..CHUNK_TILES as i32)
            .flat_map(|y| (0..CHUNK_TILES as i32).map(move |x| origin + IVec2::new(x, y)))
            .map(tiles)
            .collect()
    }

    #[test]
    fn an_overlay_leaves_holes_where_its_material_is_absent() {
        // Swept widely: one pond's bank can dominate a few chunks.
        let mut holes = 0;
        let mut total = 0;
        for cy in -5..5 {
            for cx in -5..5 {
                for tile in build_chunk(ChunkCoord(IVec2::new(cx, cy)), dirt_at) {
                    total += 1;
                    if tile.is_none() {
                        holes += 1;
                    }
                }
            }
        }
        let share = holes as f32 / total as f32;
        assert!(
            (0.5..1.0).contains(&share),
            "dirt leaves {share:.3} of the ground showing"
        );
    }

    #[test]
    fn a_shade_of_earth_only_appears_on_bare_earth() {
        for y in -200..200 {
            for x in -200..200 {
                let tile = IVec2::new(x, y);
                for shade in [dirt_mid_at, dirt_light_at] {
                    if shade(tile).is_some() {
                        assert!(dirt_at(tile).is_some(), "earth over grass at {tile}");
                    }
                }
            }
        }
    }

    #[test]
    fn bare_earth_is_shaded_rather_than_flat() {
        // One flat colour reads as a hole, not earth.
        let mut dirt = 0;
        let mut mid = 0;
        let mut light = 0;
        for y in -300..300 {
            for x in -300..300 {
                let tile = IVec2::new(x, y);
                if dirt_at(tile).is_some() {
                    dirt += 1;
                    mid += usize::from(dirt_mid_at(tile).is_some());
                    light += usize::from(dirt_light_at(tile).is_some());
                }
            }
        }
        assert!(dirt > 0, "no bare earth in range");
        let (mid, light) = (mid as f32 / dirt as f32, light as f32 / dirt as f32);
        assert!(
            (0.2..0.9).contains(&mid),
            "middle earth covers {mid:.3} of bare earth"
        );
        assert!(
            (0.05..0.7).contains(&light),
            "pale earth covers {light:.3} of bare earth"
        );
    }

    #[test]
    fn the_rim_layer_is_thinner_than_the_earth_it_rims() {
        let mut earth = 0;
        let mut rim = 0;
        for chunk in [(0, 0), (4, -3), (-7, 5), (11, 9)] {
            let coord = ChunkCoord(IVec2::from(chunk));
            earth += build_chunk(coord, dirt_at).iter().flatten().count();
            rim += build_chunk(coord, dirt_edge_at).iter().flatten().count();
        }
        assert!(rim > 0, "no rim anywhere");
        assert!(rim < earth, "the rim covers all {earth} earth tiles");
    }

    #[test]
    fn the_ground_stack_is_ordered_and_clears_nothing_above_it() {
        // Equal z draws in unspecified order and flickers.
        for depth in 1..16 {
            assert!(ground_z(depth) > ground_z(depth - 1), "flat at {depth}");
            assert!(
                ground_z(depth) < crate::scenery::footprints::FOOTPRINT_Z,
                "the ground reaches the footprints"
            );
        }
    }

    #[test]
    fn neighbouring_chunks_do_not_overlap_or_leave_a_gap() {
        let left = ChunkCoord(IVec2::new(0, 0));
        let right = ChunkCoord(IVec2::new(1, 0));
        assert_eq!(
            right.origin_tile().x - left.origin_tile().x,
            CHUNK_TILES as i32
        );
    }
}
