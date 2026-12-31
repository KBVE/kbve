//! Where the standing scenery is, by coarse cell: every loaded tree, plant and
//! stone, so what wants the few near somebody reads a handful of cells rather
//! than walking all of them each frame.
//!
//! Kept from where each was last placed, so it is a frame behind a spawn and
//! follows a tree that is moved, as a shaken one is.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::scenery::flora::Growing;
use crate::scenery::stone::Standing;
use crate::scenery::tree::Rooted;

/// World pixels a side of a cell: eight tiles.
const CELL: f32 = 8.0 * crate::world::chunk::TILE_SIZE as f32;

#[derive(Resource, Default)]
pub struct Cells {
    cells: HashMap<IVec2, Vec<Entity>>,
    at: HashMap<Entity, IVec2>,
}

fn cell_of(at: Vec2) -> IVec2 {
    (at / CELL).floor().as_ivec2()
}

impl Cells {
    /// Every tree, plant and stone that may stand within `within` of `at`:
    /// some further, never one nearer left out.
    pub fn near(&self, at: Vec2, within: f32) -> impl Iterator<Item = Entity> + '_ {
        let low = cell_of(at - Vec2::splat(within));
        let high = cell_of(at + Vec2::splat(within));
        (low.y..=high.y)
            .flat_map(move |y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .copied()
    }

    fn put(&mut self, who: Entity, at: Vec2) {
        let cell = cell_of(at);
        match self.at.insert(who, cell) {
            Some(was) if was == cell => return,
            Some(was) => self.take_from(was, who),
            None => {}
        }
        self.cells.entry(cell).or_default().push(who);
    }

    fn take(&mut self, who: Entity) {
        if let Some(was) = self.at.remove(&who) {
            self.take_from(was, who);
        }
    }

    fn take_from(&mut self, cell: IVec2, who: Entity) {
        if let Some(there) = self.cells.get_mut(&cell) {
            there.retain(|had| *had != who);
            if there.is_empty() {
                self.cells.remove(&cell);
            }
        }
    }
}

pub struct CellsPlugin;

impl Plugin for CellsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cells>()
            .add_systems(PostUpdate, keep.after(TransformSystems::Propagate));
    }
}

type Scenery = Or<(With<Rooted>, With<Growing>, With<Standing>)>;

pub(crate) fn keep(
    mut cells: ResMut<Cells>,
    placed: Query<(Entity, &GlobalTransform, Has<Growing>), (Changed<GlobalTransform>, Scenery)>,
    mut trees: RemovedComponents<Rooted>,
    mut plants: RemovedComponents<Growing>,
    mut stones: RemovedComponents<Standing>,
) {
    let gone: Vec<Entity> = trees
        .read()
        .chain(plants.read())
        .chain(stones.read())
        .collect();
    if placed.is_empty() && gone.is_empty() {
        return;
    }
    for who in gone {
        cells.take(who);
    }
    for (who, at, plant) in &placed {
        let at = match plant {
            true => crate::scenery::flora::grows_at(at.translation()),
            false => at.translation().truncate(),
        };
        cells.put(who, at);
    }
}
