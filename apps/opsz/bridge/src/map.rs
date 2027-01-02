use godot::prelude::*;
use simgrid::WalkableMap;
use simgrid::proto::Tile;

/// The town's layout. A tile's middle is at its own x and z.
#[derive(GodotClass)]
#[class(init, base=RefCounted)]
pub struct TownMap {
    base: Base<RefCounted>,
}

#[godot_api]
impl TownMap {
    #[constant]
    const WALL: i32 = opsz_town::Cell::Wall as i32;

    #[func]
    fn size() -> Vector2i {
        Vector2i::new(opsz_town::WIDTH, opsz_town::HEIGHT)
    }

    /// 0 grass, 1 road, 2 pavement, 3 floor, 4 wall.
    #[func]
    fn cell(at: Vector2i) -> i32 {
        opsz_town::cell(at.x, at.y) as i32
    }

    #[func]
    fn houses() -> Array<Rect2i> {
        opsz_town::HOUSES
            .iter()
            .map(|h| Rect2i::from_components(h.x, h.y, h.w, h.h))
            .collect()
    }

    #[func]
    fn trees() -> Array<Vector2i> {
        opsz_town::TREES
            .iter()
            .map(|&(x, y)| Vector2i::new(x, y))
            .collect()
    }

    #[func]
    fn storey_height() -> f32 {
        opsz_town::STOREY_HEIGHT
    }

    #[func]
    fn stair_links() -> Array<VarDictionary> {
        opsz_town::STAIRS
            .iter()
            .map(|stair| {
                vdict! {
                    "tile" => Vector2i::new(stair.tile.0, stair.tile.1),
                    "floor" => stair.floor,
                    "dest_floor" => stair.dest_floor,
                }
            })
            .collect()
    }

    /// Whether nothing stands between two places.
    #[func]
    fn sees(from: Vector3, to: Vector3) -> bool {
        let tile = |at: Vector3| (at.x.round() as i32, at.z.round() as i32);
        opsz_town::sees(tile(from), tile(to))
    }

    /// The tiles to go by from one to another, without the first; none if there is no way.
    #[func]
    fn way(from: Vector2i, to: Vector2i) -> Array<Vector2i> {
        let blocked = (0..opsz_town::WIDTH * opsz_town::HEIGHT)
            .map(|i| opsz_town::blocked(i % opsz_town::WIDTH, i / opsz_town::WIDTH))
            .collect();
        WalkableMap::from_blocked(opsz_town::WIDTH, opsz_town::HEIGHT, blocked)
            .find_path(Tile::new(from.x, from.y), Tile::new(to.x, to.y), 512)
            .unwrap_or_default()
            .into_iter()
            .map(|t| Vector2i::new(t.x, t.y))
            .collect()
    }
}
