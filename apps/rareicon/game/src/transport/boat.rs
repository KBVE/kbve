//! The boats, drawn: Poly Haven's pinnace rendered at sixteen facings by
//! `dist/boat/render_boat.py` and packed as the cart is, the hull a layer and
//! the sails a second over it. The sails are packed as a grey ramp with a
//! palette of their own, and each colour they are flown in is that ramp
//! dyed, so one sheet serves every faction: a faction's sails are the
//! `primary` of its heraldry, the field of its banner.
//!
//! There is no naval movement yet: `RAREICON_BOAT` moors boats on the water
//! nearest the player, the sea's or a lake's, to see them by. Sails are set while a boat
//! is under way and furled once it has been still a moment.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::tasks::{block_on, poll_once};
use bevy_tasker::SpawnedTask;
use rareicon_world::faction::faction;
use rareicon_world::settlement::RowId;
use rareicon_world::terrain::is_water;

use crate::actor::memao::STACK;
use crate::actor::player::Player;
use crate::iso::packed::{self, Layout, Packed, show};
use crate::iso::{Floored, Indexed, Nearer};
use crate::world::chunk::TILE_SIZE;

const HULL: &str = "boat/hull";
const SAILS_SET: &str = "boat/sails_set";
const SAILS_FURLED: &str = "boat/sails_furled";
const PALETTE: &str = "boat/palette.png";
const SAILS: &str = "boat/sails.png";

const FACINGS: u32 = 16;
/// Art pixels to a world pixel, as the kit draws.
const DENSITY: f32 = 2.0;
/// Undyed canvas, for a boat nobody's colours are on.
const CANVAS: [u8; 3] = [222, 212, 186];

/// Tiles from the hull's middle to its bow and stern, and to either side,
/// that must be water for a boat to lie there: the render's eighteen-tile
/// hull and its bowsprit, and a little over its five-tile beam.
const HALF_LONG: f32 = 11.0;
const HALF_WIDE: f32 = 3.0;
/// Tiles a second a boat under way makes, and radians a second it comes
/// round in when the water ahead runs out.
const WAY: f32 = 2.0;
const TURN: f32 = 0.6;
/// Seconds still before the sails are taken in: long enough that coming
/// about is not furling and setting again.
const HOLD: f32 = 1.5;
/// Art pixels the hull rides up and down on the water, and seconds a swell.
const BOB: f32 = 2.0;
const SWELL: f32 = 3.2;
/// Tiles round the player searched for water to moor in.
const REACH: i32 = 160;

pub struct BoatPlugin;

impl Plugin for BoatPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Sailcloth>()
            .init_resource::<Mooring>()
            .add_systems(Startup, load_sailcloth)
            .add_systems(Update, moor)
            .add_systems(
                PostUpdate,
                (sail, dye, float, stand_clear)
                    .chain()
                    .before(crate::iso::Placing),
            );
        #[cfg(feature = "dev")]
        app.add_systems(PostUpdate, redye.after(sail).before(dye));
    }
}

/// The grey ramp saved over: every colour is dyed from it again.
#[cfg(feature = "dev")]
fn redye(mut events: MessageReader<AssetEvent<Image>>, mut cloth: ResMut<Sailcloth>) {
    if crate::dev::reload::saved(&mut events).contains(&cloth.grey.id()) {
        for (_, filled) in cloth.dyed.values_mut() {
            *filled = false;
        }
    }
}

/// The sails' grey palette, and each colour it has been dyed, made the first
/// time a boat flies it and kept.
#[derive(Resource, Default)]
pub(crate) struct Sailcloth {
    grey: Handle<Image>,
    dyed: HashMap<[u8; 3], (Handle<Image>, bool)>,
}

fn load_sailcloth(assets: Res<AssetServer>, mut cloth: ResMut<Sailcloth>) {
    cloth.grey = assets.load(SAILS);
}

impl Sailcloth {
    fn of(&mut self, images: &mut Assets<Image>, dye: [u8; 3]) -> Handle<Image> {
        self.dyed
            .entry(dye)
            .or_insert_with(|| (images.add(row(vec![0; 4])), false))
            .0
            .clone()
    }

    fn ready(&self, dye: [u8; 3]) -> bool {
        self.dyed.get(&dye).is_some_and(|(_, filled)| *filled)
    }
}

/// A palette as an image a texel an index wide.
fn row(rgba: Vec<u8>) -> Image {
    let width = (rgba.len() / 4) as u32;
    Image::new(
        Extent3d {
            width,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// The grey ramp's `rgba` dyed `dye`: its lightest grey is the dye itself and
/// the rest darker by as much as they are. Clear and ink, the first two
/// entries, are left as they are.
fn dyed(rgba: &[u8], dye: [u8; 3]) -> Vec<u8> {
    let entries = rgba.as_chunks::<4>().0;
    let top = entries
        .iter()
        .skip(2)
        .map(|entry| entry[0])
        .max()
        .unwrap_or(u8::MAX)
        .max(1) as f32;
    entries
        .iter()
        .enumerate()
        .flat_map(|(index, entry)| match index {
            0 | 1 => *entry,
            _ => {
                let light = entry[0] as f32 / top;
                let [r, g, b] = dye.map(|channel| (channel as f32 * light).round() as u8);
                [r, g, b, entry[3]]
            }
        })
        .collect()
}

/// The colour a faction's sails are dyed: the field of its banner.
fn sailcloth_of(flies: Option<RowId>) -> [u8; 3] {
    flies
        .and_then(faction)
        .map_or(CANVAS, |row| row.heraldry.field)
}

#[derive(Component)]
pub(crate) struct Boat {
    /// Where its bow points, on the ground.
    pub(crate) heading: Vec2,
    dye: [u8; 3],
    /// Whether it is meant to make way; nothing steers one yet but the dev
    /// hook.
    under_way: bool,
    /// Seconds since it last moved or turned.
    still: f32,
    facing: usize,
    swell: f32,
    lift: f32,
    hull: Packed,
}

/// Whether sails are set on a boat still for `still` seconds.
fn set(still: f32) -> bool {
    still < HOLD
}

impl Boat {
    /// Its sails set as if it had just moved, or furled as if long still.
    pub(crate) fn hold_sails(&mut self, set: bool) {
        let still = if set { 0.0 } else { HOLD };
        if self.still != still {
            self.still = still;
        }
    }
}

/// A boat lying still at `at` in world pixels, its bow along `heading`, in
/// the colours of `flies`.
pub(crate) fn moored(
    commands: &mut Commands,
    assets: &AssetServer,
    images: &mut Assets<Image>,
    cloth: &mut Sailcloth,
    at: Vec2,
    heading: Vec2,
    flies: Option<RowId>,
) -> Entity {
    let asked = Asked {
        dye: sailcloth_of(flies),
        under_way: false,
        facing: None,
    };
    launch(commands, assets, images, cloth, at, heading, &asked)
}

#[derive(Component)]
struct Sails {
    set: Packed,
    furled: Packed,
}

/// A boat at `at` in world pixels, its bow along `heading`, as `asked`.
fn launch(
    commands: &mut Commands,
    assets: &AssetServer,
    images: &mut Assets<Image>,
    cloth: &mut Sailcloth,
    at: Vec2,
    heading: Vec2,
    asked: &Asked,
) -> Entity {
    let Asked { dye, under_way, .. } = *asked;
    let sails = commands
        .spawn((
            Sails {
                set: Packed::new(assets, SAILS_SET),
                furled: Packed::new(assets, SAILS_FURLED),
            },
            Sprite::default(),
            Indexed(cloth.of(images, dye)),
            Anchor::BOTTOM_CENTER,
            // In front of the hull at the same foot. What of the sails the
            // hull hides was cut out when they were rendered.
            Transform::from_xyz(0.0, 0.0, STACK),
            Nearer::default(),
            Visibility::Hidden,
        ))
        .id();
    commands
        .spawn((
            Boat {
                heading,
                dye,
                under_way,
                still: if under_way { 0.0 } else { HOLD },
                facing: packed::facing(heading, FACINGS),
                swell: (at.x * 0.37 + at.y * 0.61).sin() * SWELL,
                lift: 0.0,
                hull: Packed::new(assets, HULL),
            },
            Sprite::default(),
            Indexed(assets.load(PALETTE)),
            Anchor::BOTTOM_CENTER,
            Transform::from_translation(at.extend(0.0)),
            // On the water, which lies at the level every other is measured
            // from, whatever the bed under it.
            Floored(0.0),
            Nearer::default(),
            Visibility::Hidden,
        ))
        .add_child(sails)
        .id()
}

/// Each colour a boat flies, dyed from the grey ramp once that has loaded.
fn dye(mut images: ResMut<Assets<Image>>, mut cloth: ResMut<Sailcloth>) {
    if cloth.dyed.values().all(|(_, filled)| *filled) {
        return;
    }
    let Some(grey) = images.get(&cloth.grey).and_then(|image| image.data.clone()) else {
        return;
    };
    for (dye, (handle, filled)) in cloth.dyed.iter_mut() {
        if !*filled {
            let _ = images.insert(&*handle, row(dyed(&grey, *dye)));
            *filled = true;
        }
    }
}

/// Each boat's hull: its facing, and how high the swell has it.
fn float(
    time: Res<Time>,
    assets: Res<AssetServer>,
    layouts: Res<Assets<Layout>>,
    mut boats: Query<(&mut Boat, &mut Sprite, &mut Anchor, &mut Visibility)>,
) {
    let now = time.elapsed_secs();
    for (mut boat, mut sprite, mut anchor, mut shown) in &mut boats {
        let Some(cell) = boat.hull.cell(&layouts) else {
            continue;
        };
        let rise = (std::f32::consts::TAU * (now + boat.swell) / SWELL).sin() * BOB;
        // Whole art pixels, or the hull shimmers along its planks as it rises.
        let lift = rise.round() - cell as f32 / 2.0;
        if boat.lift != lift {
            boat.lift = lift;
        }
        let facing = packed::facing(boat.heading, FACINGS);
        if boat.facing != facing {
            boat.facing = facing;
        }
        let Some((sheet, rect, raised)) = boat.hull.cut(&assets, &layouts, facing, |_| 0, lift)
        else {
            continue;
        };
        show(&mut sprite, &mut anchor, sheet, rect, raised, DENSITY);
        shown.set_if_neq(Visibility::Inherited);
    }
}

/// Each boat's sails, set or furled as it is under way or still, and shown
/// once their colour has been dyed.
fn sail(
    assets: Res<AssetServer>,
    layouts: Res<Assets<Layout>>,
    cloth: Res<Sailcloth>,
    boats: Query<&Boat>,
    mut sails: Query<(
        &mut Sails,
        &ChildOf,
        &mut Sprite,
        &mut Anchor,
        &mut Visibility,
    )>,
) {
    for (mut sails, parent, mut sprite, mut anchor, mut shown) in &mut sails {
        let Ok(boat) = boats.get(parent.parent()) else {
            continue;
        };
        let layer = match set(boat.still) {
            true => &mut sails.set,
            false => &mut sails.furled,
        };
        let Some((sheet, rect, raised)) =
            layer.cut(&assets, &layouts, boat.facing, |_| 0, boat.lift)
        else {
            continue;
        };
        show(&mut sprite, &mut anchor, sheet, rect, raised, DENSITY);
        if cloth.ready(boat.dye) {
            shown.set_if_neq(Visibility::Inherited);
        }
    }
}

/// World units from its foot down to a sprite's lowest row.
fn bottom(sprite: &Sprite, anchor: &Anchor) -> f32 {
    let height = sprite.custom_size.map_or(0.0, |size| size.y);
    -(anchor.0.y + 0.5) * height
}

/// Hull and sails drawn nearer by one amount, enough to lift the near side
/// of the hull, which is drawn below the waterline under its middle, out of
/// the water's surface.
fn stand_clear(
    boats: Query<(Entity, &Sprite, &Anchor, &Children), With<Boat>>,
    sails: Query<(), With<Sails>>,
    mut drawn: Query<&mut Nearer>,
) {
    for (entity, sprite, anchor, children) in &boats {
        let nearer = crate::iso::cards::clear_of_the_ground(bottom(sprite, anchor));
        let parts = children.iter().filter(|child| sails.contains(*child));
        for part in std::iter::once(entity).chain(parts) {
            if let Ok(mut at) = drawn.get_mut(part)
                && at.0 != nearer
            {
                at.0 = nearer;
            }
        }
    }
}

/// `RAREICON_BOAT`: boats to moor on the water nearest the player, a comma
/// apart, each its sails' colour -- a faction's ref, `#rrggbb` for a faction
/// not yet written, or `plain` -- then `:set` for one under way, and `@n`
/// to lie at facing `n` rather than along the water.
///
///   RAREICON_BOAT=rareicon,#8c2f2f:set,plain@4
#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    dye: [u8; 3],
    under_way: bool,
    facing: Option<u32>,
}

fn asked(said: &str) -> Vec<Asked> {
    said.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| {
            let (item, facing) = match item.split_once('@') {
                Some((item, facing)) => (item, facing.trim().parse::<u32>().ok()),
                None => (item, None),
            };
            let (dye, under_way) = match item.strip_suffix(":set") {
                Some(dye) => (dye.trim(), true),
                None => (item, false),
            };
            Asked {
                dye: colour(dye),
                under_way,
                facing,
            }
        })
        .collect()
}

fn colour(said: &str) -> [u8; 3] {
    if let Some(hex) = said.strip_prefix('#')
        && hex.len() == 6
        && let Ok(rgb) = u32::from_str_radix(hex, 16)
    {
        return [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    }
    match said {
        "plain" | "" => CANVAS,
        slug => sailcloth_of(Some(RowId::of(slug))),
    }
}

/// Whether a boat lies clear of every bank with its middle at `at` and its
/// bow along `heading`, both in tiles.
fn afloat(at: Vec2, heading: Vec2) -> bool {
    let across = heading.perp();
    (-HALF_LONG as i32..=HALF_LONG as i32).all(|along| {
        [-HALF_WIDE, 0.0, HALF_WIDE].into_iter().all(|side| {
            let point = at + heading * along as f32 + across * side;
            is_water(point.round().as_ivec2())
        })
    })
}

/// Up to `count` places a boat lies afloat, nearest `from` first, in tiles,
/// each with the heading it lies along; kept apart so none overlap.
fn moorings(from: IVec2, count: usize) -> Vec<(Vec2, Vec2)> {
    let headings: Vec<Vec2> = (0..FACINGS)
        .map(|n| Vec2::from_angle(n as f32 / FACINGS as f32 * std::f32::consts::TAU))
        .collect();
    let mut found: Vec<(Vec2, Vec2)> = Vec::new();
    for ring in 0..REACH {
        for x in -ring..=ring {
            for y in -ring..=ring {
                if x.abs() != ring && y.abs() != ring {
                    continue;
                }
                let tile = from + IVec2::new(x, y);
                if !is_water(tile) {
                    continue;
                }
                let at = tile.as_vec2();
                if found
                    .iter()
                    .any(|(other, _)| other.distance(at) < HALF_LONG * 2.0 + 1.0)
                {
                    continue;
                }
                if let Some(heading) = headings.iter().find(|h| afloat(at, **h)) {
                    found.push((at, *heading));
                    if found.len() == count {
                        return found;
                    }
                }
            }
        }
    }
    found
}

/// The dev hook's search, run once off the frame, and the boats it asked for.
#[derive(Resource, Default)]
struct Mooring {
    searching: Option<(Vec<Asked>, SpawnedTask<Vec<(Vec2, Vec2)>>)>,
    done: bool,
}

#[allow(clippy::too_many_arguments)]
fn moor(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut cloth: ResMut<Sailcloth>,
    mut mooring: ResMut<Mooring>,
    time: Res<Time>,
    player: Query<&Transform, With<Player>>,
    mut boats: Query<(&mut Boat, &mut Transform), Without<Player>>,
) {
    under_way(&time, &mut boats);
    if mooring.done {
        return;
    }
    if let Some((_, task)) = mooring.searching.as_mut() {
        let Some(found) = block_on(poll_once(task)) else {
            return;
        };
        let (wanted, _) = mooring.searching.take().expect("searching");
        mooring.done = true;
        if found.is_empty() {
            warn!("RAREICON_BOAT: no water within {REACH} tiles to moor in");
        }
        for (asked, (at, heading)) in wanted.iter().zip(found) {
            let heading = match asked.facing {
                Some(facing) => facing_heading(facing).unwrap_or(heading),
                None => heading,
            };
            let world = at * TILE_SIZE as f32;
            info!("RAREICON_BOAT: a boat moored at {world:?}");
            launch(
                &mut commands,
                &assets,
                &mut images,
                &mut cloth,
                world,
                heading,
                asked,
            );
        }
        return;
    }
    let Some(said) = crate::dev::asked("boat") else {
        mooring.done = true;
        return;
    };
    let Ok(at) = player.single() else {
        return;
    };
    let wanted = asked(&said);
    let from = (at.translation.truncate() / TILE_SIZE as f32)
        .floor()
        .as_ivec2();
    let count = wanted.len();
    mooring.searching = Some((
        wanted,
        bevy_tasker::spawn(async move { moorings(from, count) }),
    ));
}

/// The heading, on the ground, that facing `n` of the renders shows.
fn facing_heading(n: u32) -> Option<Vec2> {
    (0..360)
        .map(|degree| Vec2::from_angle((degree as f32).to_radians()))
        .find(|heading| packed::facing(*heading, FACINGS) == n as usize)
}

/// Each boat meant to be under way, sailed on along its heading and brought
/// round where the water ahead runs out; and each one's time still.
fn under_way(time: &Time, boats: &mut Query<(&mut Boat, &mut Transform), Without<Player>>) {
    let delta = time.delta_secs();
    for (mut boat, mut at) in boats.iter_mut() {
        if !boat.under_way {
            if boat.still < HOLD {
                boat.still += delta;
            }
            continue;
        }
        boat.still = 0.0;
        let here = at.translation.truncate() / TILE_SIZE as f32;
        let ahead = here + boat.heading * WAY * delta;
        if afloat(ahead, boat.heading) {
            at.translation = (ahead * TILE_SIZE as f32).extend(at.translation.z);
        } else {
            let heading = Vec2::from_angle(TURN * delta).rotate(boat.heading);
            boat.heading = heading;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREYS: [u8; 16] = [
        0, 0, 0, 0, 28, 18, 26, 255, 120, 120, 120, 255, 240, 240, 240, 255,
    ];

    #[test]
    fn the_lightest_grey_is_the_dye_and_clear_and_ink_are_kept() {
        let out = dyed(&GREYS, [200, 100, 50]);
        assert_eq!(&out[..8], &GREYS[..8]);
        assert_eq!(&out[12..], &[200, 100, 50, 255]);
        assert_eq!(&out[8..12], &[100, 50, 25, 255]);
    }

    #[test]
    fn a_boat_flies_its_factions_field() {
        let realm = faction(RowId::of("rareicon")).expect("no Rareicon");
        assert_eq!(sailcloth_of(Some(realm.id)), realm.heraldry.field);
        assert_eq!(sailcloth_of(None), CANVAS);
    }

    #[test]
    fn the_dev_hook_reads_colours_states_and_facings() {
        let said = asked("rareicon, #8c2f2f:set ,plain@4");
        assert_eq!(said.len(), 3);
        assert_eq!(said[0].dye, sailcloth_of(Some(RowId::of("rareicon"))));
        assert!(!said[0].under_way);
        assert_eq!(said[1].dye, [0x8c, 0x2f, 0x2f]);
        assert!(said[1].under_way);
        assert_eq!(said[2].dye, CANVAS);
        assert_eq!(said[2].facing, Some(4));
    }

    #[test]
    fn every_facing_has_a_heading() {
        for n in 0..FACINGS {
            let heading = facing_heading(n).expect("no heading");
            assert_eq!(packed::facing(heading, FACINGS), n as usize);
        }
    }

    #[test]
    fn sails_are_furled_only_once_still_a_while() {
        assert!(set(0.0));
        assert!(set(HOLD / 2.0));
        assert!(!set(HOLD));
    }
}
