//! Who may go into a building, what of it the camera may show, how it is
//! glazed, and its doors: each on the building's own entity, or an entity of
//! its own, so one layout is raised once and dressed for wherever it stands
//! -- a chapel in a village, the same chapel the sealed heart of a graveyard.
//!
//! What a building is dressed in by default is read off its plan, so a row
//! says it once: a building gathered in to worship is glazed in colour. A
//! change of dress -- a lock, a new owner, other windows -- is a change to
//! the component, and what draws it follows the change.
//!
//! The camera never shows more than its viewer may see: a building the
//! viewer may not enter is [`Sight::Sealed`] to them, and is never cut open
//! for them from outside. That is only what is drawn. What stands inside a
//! sealed building is the server's to keep from a client until it is let in.

use bevy_math::{IVec2, Vec2};

use crate::great_doors::Hung;
use crate::structures::{Edge, Gap, Plan, Purpose, Side};

/// A key, by a hash of its item's ref, as a row is named.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(pub u64);

impl Key {
    /// The key whose item's ref is `slug`.
    pub const fn of(slug: &str) -> Key {
        Key(crate::sheet::NpcId::of(slug).0)
    }
}

/// The keys among `items`: each `docs/itemdb` row carried is the key its ref
/// names, so a lock cut for an item opens for whoever carries one of it.
pub fn keys_of(items: impl IntoIterator<Item = crate::items::Item>) -> Vec<Key> {
    let mut keys: Vec<Key> = items
        .into_iter()
        .filter_map(crate::items::Item::key)
        .map(|item| Key::of(&crate::items::get(item).r#ref))
        .collect();
    keys.sort_unstable_by_key(|key| key.0);
    keys.dedup();
    keys
}

/// Whoever asks to go in or to see: a player, and the keys they carry.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bearer<'a> {
    /// Their player, if they are one.
    pub player: Option<u64>,
    /// The keys they carry.
    pub keys: &'a [Key],
}

/// Who may go into a building.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    /// Anyone.
    #[default]
    Open,
    /// Whoever carries the key.
    Locked(Key),
    /// Its owner, a player.
    Owned(u64),
    /// Nobody from the open world: a raid's or a dungeon's own copy, gone
    /// into by being sent there.
    Instanced,
}

impl Access {
    /// Whether `bearer` may go in.
    pub fn admits(self, bearer: Bearer) -> bool {
        match self {
            Access::Open => true,
            Access::Locked(key) => bearer.keys.contains(&key),
            Access::Owned(owner) => bearer.player == Some(owner),
            Access::Instanced => false,
        }
    }

    /// What the camera may show `bearer` of it from outside: all of it, cut
    /// open as if they stood inside, only where they could.
    pub fn sight(self, bearer: Bearer) -> Sight {
        match self.admits(bearer) {
            true => Sight::Open,
            false => Sight::Sealed,
        }
    }
}

/// What the camera may show of a building to a body outside it.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sight {
    /// Cut open, faded or holed for whoever stands behind it.
    #[default]
    Open,
    /// Never opened from outside: whoever stands behind it is drawn over it.
    Sealed,
}

/// What a building's windows are glazed with.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Glazing {
    /// Clear glass.
    #[default]
    Plain,
    /// Leaded panes of colour, lit from inside.
    Stained,
}

impl Glazing {
    /// What `plan` is glazed with unless it is changed: in colour where it
    /// has a nave, clear everywhere else.
    pub fn of(plan: &Plan) -> Glazing {
        match plan.rooms.iter().any(|room| room.purpose == Purpose::Nave) {
            true => Glazing::Stained,
            false => Glazing::Plain,
        }
    }

    /// The kit piece a window drawn as `piece` is in this glazing: every
    /// other piece as it is.
    pub fn piece(self, piece: &str) -> String {
        match self {
            Glazing::Plain => piece.to_string(),
            Glazing::Stained => {
                piece
                    .replacen("_window_", "_stained_", 1)
                    .replacen("st_lancet_", "st_slancet_", 1)
            }
        }
    }
}

/// Whether a door stands open, is shut, or is locked.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DoorState {
    /// Walked through.
    #[default]
    Open,
    /// Opened by whoever walks at it.
    Shut,
    /// Opened only by whoever carries the key.
    Locked(Key),
}

impl DoorState {
    /// Whether `bearer` may pass it.
    pub fn passes(self, bearer: Bearer) -> bool {
        match self {
            DoorState::Open | DoorState::Shut => true,
            DoorState::Locked(key) => bearer.keys.contains(&key),
        }
    }

    /// Whether its leaf stands in its doorway.
    pub fn closed(self) -> bool {
        self != DoorState::Open
    }
}

/// A door of a house: where it is in the house's plan and in the world, and
/// how it stands at rest, as every end hears from the authority (see
/// [`crate::great_doors::DoorOpen`]).
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Door {
    /// The house.
    pub house: u16,
    /// Where it is hung in the world: what names it on every end.
    pub hung: Hung,
    /// Which storey's wall.
    pub storey: u8,
    /// The tile inside it, in the house's plan.
    pub tile: IVec2,
    /// Which side of the tile.
    pub side: Side,
    /// Open, shut or locked.
    pub state: DoorState,
}

impl Door {
    /// Where its piece stands, in tiles from its house's corner, as the
    /// house raises it.
    pub fn at(&self) -> Vec2 {
        Edge::of(self.storey, self.tile, self.side).middle()
    }
}

/// Whether a dev's list of houses, `asked` -- `all`, or house ids by commas,
/// as `RAREICON_SEAL` and `RAREICON_SHUT` are written -- names `house`.
pub fn named(asked: &str, house: u16) -> bool {
    asked.trim() == "all"
        || asked
            .split(',')
            .any(|id| id.trim().parse::<u16>().ok() == Some(house))
}

/// What a dev's `RAREICON_LOCK`, `asked`, locks: the key its item ref names,
/// and the houses after `@`, as [`named`] reads them -- `unknown-key@all`.
pub fn lock_asked(asked: &str) -> Option<(Key, &str)> {
    let (key, houses) = asked.split_once('@')?;
    Some((Key::of(key.trim()), houses))
}

/// How a dev's `RAREICON_SHUT` and `RAREICON_LOCK`, as `shut` and `lock`, rest
/// house `house`'s doors: locked over shut, and `None` where neither names it.
pub fn asked_rest(shut: Option<&str>, lock: Option<&str>, house: u16) -> Option<DoorState> {
    if let Some((key, houses)) = lock.and_then(lock_asked)
        && named(houses, house)
    {
        return Some(DoorState::Locked(key));
    }
    shut.is_some_and(|shut| named(shut, house))
        .then_some(DoorState::Shut)
}

/// Every single door of `plan`, open, as `house` stands with its corner on
/// `corner`: a double door's two leaves are an arch's width, and stand open.
pub fn doors(house: u16, corner: IVec2, plan: &Plan) -> impl Iterator<Item = Door> + '_ {
    plan.openings
        .iter()
        .filter(|opening| opening.gap == Gap::Door)
        .map(move |opening| {
            let edge = Edge::of(opening.storey, opening.tile, opening.side);
            (opening, edge)
        })
        .map(move |(opening, edge)| Door {
            house,
            hung: Hung {
                storey: opening.storey,
                tile: corner + edge.tile,
                along_x: edge.along_x,
            },
            storey: opening.storey,
            tile: opening.tile,
            side: opening.side,
            state: DoorState::Open,
        })
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use std::collections::HashMap;

    use bevy_app::{App, Plugin, Update};
    use bevy_ecs::prelude::*;

    use super::{Access, Door, DoorState, Glazing, doors};
    use crate::great_doors::{DoorId, DoorOpen, Swinging};
    use crate::settlement::Building;

    /// A door of a building, by the building's entity.
    #[derive(Component, Debug, PartialEq, Eq)]
    #[relationship(relationship_target = Doors)]
    pub struct DoorOf(pub Entity);

    /// A building's doors, which go when it goes.
    #[derive(Component, Debug, Default, PartialEq, Eq)]
    #[relationship_target(relationship = DoorOf, linked_spawn)]
    pub struct Doors(Vec<Entity>);

    impl Doors {
        /// Each door's entity.
        pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
            self.0.iter().copied()
        }
    }

    /// Every building dressed as it stands: open, glazed as its plan says,
    /// and its doors on entities of their own; dressed again when what it is
    /// built as changes. A client hosting its own world has both ends in one
    /// `App`, and adds this once.
    pub struct AccessPlugin;

    impl Plugin for AccessPlugin {
        fn build(&self, app: &mut App) {
            app.add_systems(
                Update,
                (dress, crate::deed::held, rest.after(Swinging)).chain(),
            );
        }
    }

    /// A building not yet dressed, or rebuilt since it was.
    type Undressed = Or<(Without<Access>, Changed<Building>)>;

    /// A building, its doors, and whether it is dressed yet.
    type Dressing<'a> = (Entity, &'a Building, Option<&'a Doors>, Has<Access>);

    /// Each house door at rest as the authority last said, as it is spawned
    /// and whenever that changes: open where nothing says otherwise.
    pub fn rest(
        mut doors: Query<&mut Door>,
        held: Query<&DoorOpen>,
        changed: Query<(), Changed<DoorOpen>>,
        mut gone: RemovedComponents<DoorOpen>,
    ) {
        let fresh = doors.iter_mut().any(|door| door.is_added());
        if !fresh && changed.is_empty() && gone.read().count() == 0 {
            return;
        }
        let rests: HashMap<_, DoorState> = held
            .iter()
            .filter_map(|door| match door.door {
                DoorId::House(hung) => Some((hung, door.rest())),
                DoorId::Great(_) => None,
            })
            .collect();
        for mut door in &mut doors {
            let wanted = rests.get(&door.hung).copied().unwrap_or_default();
            if door.state != wanted {
                door.state = wanted;
            }
        }
    }

    /// Each building new or rebuilt given its access and glazing where it has
    /// none, and its doors afresh.
    pub fn dress(mut commands: Commands, buildings: Query<Dressing, Undressed>) {
        for (entity, building, had, dressed) in &buildings {
            let Some(row) = crate::settlement::find(building.id) else {
                continue;
            };
            let Ok(plan) = crate::estate::plan_of(row, building.facing, building.style) else {
                continue;
            };
            // A chunk let go of under a moving player despawns its buildings
            // in the same frame this is queued.
            if !dressed {
                commands
                    .entity(entity)
                    .try_insert((Access::default(), Glazing::of(plan)));
            }
            for door in had.into_iter().flat_map(Doors::iter) {
                commands.entity(door).try_despawn();
            }
            // Queued on the building, so its going takes them with it: spawned
            // apart, a door outlived it, with no building to say what it was.
            let hung: Vec<Door> = doors(building.house, building.corner, plan).collect();
            commands
                .entity(entity)
                .queue_silenced(move |mut building: EntityWorldMut| {
                    for door in hung {
                        building.with_related::<DoorOf>(door);
                    }
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IRON: Key = Key::of("iron-key");

    #[test]
    fn a_lock_admits_only_its_key_and_a_house_only_its_owner() {
        let none = Bearer::default();
        let keyed = Bearer {
            player: Some(7),
            keys: &[IRON],
        };
        assert!(Access::Open.admits(none));
        assert!(!Access::Locked(IRON).admits(none));
        assert!(Access::Locked(IRON).admits(keyed));
        assert!(Access::Owned(7).admits(keyed));
        assert!(!Access::Owned(8).admits(keyed));
        assert!(!Access::Instanced.admits(keyed));
        assert_eq!(Access::Locked(IRON).sight(none), Sight::Sealed);
        assert_eq!(Access::Locked(IRON).sight(keyed), Sight::Open);
    }

    /// A key carried is the key its row names, and a lock cut for it opens
    /// for its bearer; what else they carry opens nothing it is not cut for.
    #[test]
    fn a_key_carried_opens_the_lock_cut_for_it() {
        use crate::items::{Item, key_of};
        let brass = key_of("unknown-key").expect("the unknown key is a row");
        let ore = key_of("iron-ore").expect("iron ore is a row");
        let keys = keys_of([Item::Thing(ore), Item::Thing(brass), Item::Thing(brass)]);
        assert_eq!(keys.len(), 2);
        let bearer = Bearer {
            player: None,
            keys: &keys,
        };
        assert!(DoorState::Locked(Key::of("unknown-key")).passes(bearer));
        assert!(!DoorState::Locked(Key::of("boss-key")).passes(bearer));
        assert!(Access::Locked(Key::of("unknown-key")).admits(bearer));
    }

    #[test]
    fn a_dev_names_every_house_or_those_listed() {
        let (key, houses) = lock_asked("unknown-key@1,3").unwrap();
        assert_eq!(key, Key::of("unknown-key"));
        assert!(named(houses, 3));
        assert_eq!(lock_asked("unknown-key"), None);
        assert!(named("all", 3));
        assert!(named("1, 3", 3));
        assert!(!named("1,4", 3));
    }

    #[test]
    fn a_locked_door_passes_only_its_key_and_a_shut_one_anyone() {
        let none = Bearer::default();
        assert!(DoorState::Shut.passes(none));
        assert!(!DoorState::Locked(IRON).passes(none));
        assert!(DoorState::Locked(IRON).passes(Bearer {
            player: None,
            keys: &[IRON],
        }));
        assert!(!DoorState::Open.closed());
        assert!(DoorState::Shut.closed());
    }

    /// A building with a nave is glazed in colour, and its windows and
    /// lancets drawn stained; a house's are clear.
    #[test]
    fn a_church_is_glazed_in_colour() {
        let mut chapel = false;
        for house in crate::structures::houses() {
            let glazing = Glazing::of(house.plan);
            let nave = house
                .plan
                .rooms
                .iter()
                .any(|room| room.purpose == Purpose::Nave);
            assert_eq!(glazing == Glazing::Stained, nave, "house {}", house.id);
            chapel |= nave;
        }
        assert!(chapel, "no church to glaze");
        assert_eq!(Glazing::Stained.piece("st_window_x"), "st_stained_x");
        assert_eq!(Glazing::Stained.piece("st_lancet_y"), "st_slancet_y");
        assert_eq!(Glazing::Stained.piece("st_wall_x"), "st_wall_x");
        assert_eq!(Glazing::Plain.piece("st_window_x"), "st_window_x");
    }

    /// Every single door of every house is one of its own, standing where the
    /// house raises its door piece.
    #[test]
    fn every_door_stands_where_its_piece_does() {
        let mut found = 0;
        for house in crate::structures::houses() {
            let pieces = house.pieces();
            for door in doors(house.id, house.corner, house.plan) {
                let piece = pieces
                    .iter()
                    .find(|(placed, layer)| layer.storey == door.storey && placed.at == door.at());
                let (placed, _) = piece.expect("a door with no piece");
                assert!(placed.piece.contains("_door_"), "{}", placed.piece);
                found += 1;
            }
        }
        assert!(found > 0, "no door anywhere");
    }

    /// `generated::stream` is exclusive and unordered against `dress`, so it
    /// can despawn a place between `dress` being run and its commands landing.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_building_gone_before_its_dressing_lands_leaves_no_doors() {
        use bevy_ecs::prelude::*;
        use bevy_ecs::schedule::ScheduleBuildSettings;

        use crate::settlement::Building;

        fn gone(world: &mut World) {
            let mut buildings = world.query_filtered::<Entity, With<Building>>();
            let all: Vec<Entity> = buildings.iter(world).collect();
            assert!(!all.is_empty());
            for building in all {
                world.despawn(building);
            }
        }

        let mut world = World::new();
        crate::settlement::spawn(&mut world);
        let mut schedule = Schedule::default();
        schedule.set_build_settings(ScheduleBuildSettings {
            auto_insert_apply_deferred: false,
            ..Default::default()
        });
        schedule.add_systems((dress, gone.after(dress)));
        schedule.run(&mut world);
        assert_eq!(world.query::<&Door>().iter(&world).count(), 0);
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn a_building_is_dressed_once_and_its_doors_go_with_it() {
        use bevy_app::App;
        use bevy_ecs::prelude::*;

        let mut app = App::new();
        app.add_plugins(AccessPlugin)
            .add_systems(bevy_app::Startup, crate::settlement::spawn);
        app.update();
        app.update();
        let world = app.world_mut();
        let mut buildings = world.query_filtered::<(Entity, &Doors), With<Access>>();
        let (building, doors) = buildings
            .iter(world)
            .next()
            .map(|(entity, doors)| (entity, doors.iter().collect::<Vec<_>>()))
            .expect("a building with a door");
        assert!(!doors.is_empty());
        let mut every = world.query::<&Door>();
        let before = every.iter(world).count();
        world.entity_mut(building).despawn();
        assert_eq!(every.iter(world).count(), before - doors.len());
    }
}
