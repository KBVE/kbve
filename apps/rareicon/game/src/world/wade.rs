//! How much of somebody standing in a pond is under it. The bed is sunk under
//! them by as much (see `iso::sunk`), so the surface itself crosses them there.

use bevy::prelude::*;

use crate::GameSet;
use crate::actor::memao;
use crate::actor::minion::Minion;
use crate::actor::player::Character;
use crate::world::chunk::world_to_tile;
use crate::world::water::wet_at;

/// How deep the water gets, in world pixels of a figure, whose body is the top
/// forty-one of a forty-eight pixel cell. Waist high: a figure that can be
/// wholly swallowed needs a swimming stroke to go with it.
const DEEPEST: f32 = 17.0;

/// Where the water touches a figure standing in the shallowest water there is,
/// measured up the cell from its bottom. Under the drawn foot rather than at
/// it: a waterline that starts at the ankle looks like a figure standing on
/// the water rather than in it.
pub const SOLE: f32 = 2.0;

const _: () = assert!(SOLE < memao::FEET);

/// What a body is standing in, kept so the tiles around it are only read
/// when it moves onto another one. A figure is sounded for it, and anything
/// else that carries one -- a cart, a slime -- is sounded the same way.
#[derive(Component)]
pub struct Wading {
    tile: Option<IVec2>,
    /// How far up them the water comes, in world pixels.
    pub depth: f32,
    /// Where the shallowest water touches them, up from where they stand.
    pub sole: f32,
}

impl Default for Wading {
    fn default() -> Self {
        Self::touching(SOLE)
    }
}

impl Wading {
    /// A body the shallowest water touches `sole` world pixels up from where
    /// it stands.
    pub fn touching(sole: f32) -> Self {
        Self {
            tile: None,
            depth: 0.0,
            sole,
        }
    }

    /// Where the surface cuts across them, measured up from where they stand:
    /// the reflection turns over here.
    pub fn waterline(&self) -> f32 {
        self.sole + self.depth
    }

    pub fn wet(&self) -> bool {
        self.depth > 0.0
    }
}

pub struct WadePlugin;

impl Plugin for WadePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, sound.in_set(GameSet::Present));
    }
}

/// How deep the water is where a figure stands, in world pixels of them.
///
/// Measured against the nearest dry tile rather than read from the pond's
/// depth field, which is an estimate off the field's slope and jumps several
/// tiles where that flattens -- a wader would drop to their chest and back in
/// one step.
pub(crate) fn depth_at(at: Vec2) -> f32 {
    // Asked of the pixel they stand on, not of the tile's corners: the
    // waterline runs through a tile, and half of one is dry ground somebody
    // can stand on without being in the pond.
    if crate::museum::floor().is_some() || !wet_at(at) || rareicon_world::bridge::on_deck(at) {
        return 0.0;
    }
    rareicon_world::wade::depth(world_to_tile(at)) * DEEPEST
}

/// How deep the water is under each figure, kept on them so the ripples and
/// the reflection read one answer.
fn sound(
    mut commands: Commands,
    mut walkers: Query<
        (Entity, &GlobalTransform, Option<&mut Wading>),
        Or<(With<Character>, With<Minion>, With<Wading>)>,
    >,
) {
    for (who, at, wading) in &mut walkers {
        let Some(mut wading) = wading else {
            commands.entity(who).insert(Wading::default());
            continue;
        };

        let stands = at.translation().truncate();
        let here = world_to_tile(stands);
        if wading.tile == Some(here) {
            continue;
        }
        wading.tile = Some(here);
        wading.depth = depth_at(stands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::TILE_SIZE;
    use crate::world::terrain::is_water;

    /// A body on a bridge walks over the water rather than through it, and
    /// one in the water beside the deck is in it.
    #[test]
    fn nobody_wades_on_a_bridge() {
        let span = (-3..3)
            .flat_map(|y| (-3..3).map(move |x| IVec2::new(x, y)))
            .flat_map(|province| rareicon_world::settle::roads_in(province).to_vec())
            .flat_map(|road| road.bridges)
            .next()
            .expect("a bridge near the spawn");
        let tile = TILE_SIZE as f32;
        let over: Vec<IVec2> = span
            .tiles()
            .filter(|at| is_water(*at) && wet_at((at.as_vec2() + Vec2::splat(0.5)) * tile))
            .collect();
        assert!(!over.is_empty(), "a bridge over no water");
        for at in &over {
            assert_eq!(depth_at((at.as_vec2() + Vec2::splat(0.5)) * tile), 0.0);
        }
        let across = if span.along_x { IVec2::Y } else { IVec2::X };
        let beside = over
            .iter()
            .flat_map(|at| (2..12).flat_map(move |k| [*at + across * k, *at - across * k]))
            .filter(|at| !span.holds(*at))
            .find(|at| is_water(*at) && wet_at((at.as_vec2() + Vec2::splat(0.5)) * tile))
            .expect("water beside the bridge");
        assert!(depth_at((beside.as_vec2() + Vec2::splat(0.5)) * tile) > 0.0);
    }
}
