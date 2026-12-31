//! What holds things: any entity with a [`Store`] is a grid of cells the
//! player opens beside the bag when near it, by clicking it once picked or by
//! I while it is picked. Picked, it glows rather than wearing a figure's ring.
//!
//! The kit's crates placed in a scene (the starship's hold) are stores of
//! that scene's hold: near any one of them, every store of the hold can be
//! searched from the list beside the open one (`inventory_ui`).
//!
//! What the stores, the bag and the gear hold is kept on the player's
//! machine as `kbve.item.v1.ItemsKept` ([`Saved`]), `items` of the save
//! (`base::save`). `RENTEARTH_HOLD=1` opens the nearest store
//! in reach once, for a shot.

use std::collections::HashMap;

use bevy::asset::AssetId;
use bevy::prelude::*;
use bevy_inventory::grid::Grid;
use kbve_proto::kbve::item::v1::{GridContents, GridPlacement, HeldItem, ItemsKept, WornKept};

use crate::actors::figure::{Selected, Unringed};
use crate::actors::people::Player;
use crate::actors::select::{Clicked, Targetable};
use crate::items::gear::Slot;
use crate::items::inventory::{BAG, Bag, Equipment, stow_in};
use crate::items::kinds::{Item, ItemDef, ItemDefs};
use crate::places::scene::pieces::Placed;
use crate::ui::inventory::Open;

/// Metres from the player a store opens from, and stays open within.
pub const REACH: f32 = 3.0;
/// Metres from any store of a hold within which the whole hold is searched.
pub const HOLD: f32 = 6.0;

const GLOW: LinearRgba = LinearRgba::rgb(0.35, 0.28, 0.12);
/// Seconds after the last change before what is kept is written.
const SETTLE: f32 = 1.0;
const BAG_KEY: &str = "player/bag";
/// The kit's crate pieces, by the start of their name.
const CRATE: &str = "crate__";
/// The itemdb rows the kit's crates and canisters are.
const CRATE_ROW: &str = "ship-crate";
const CANISTER_ROW: &str = "ship-canister";

pub struct StoragePlugin;

impl Plugin for StoragePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Saved::found())
            .init_resource::<Opened>()
            .add_systems(
                Update,
                (
                    stocked,
                    (opened, shown, left_behind)
                        .chain()
                        .in_set(crate::base::Phase::React),
                ),
            )
            .add_systems(Last, keep)
            .add_observer(lit)
            .add_observer(unlit);
    }
}

#[derive(Component, Clone, Debug)]
#[require(Targetable, Unringed)]
pub struct Store {
    pub name: String,
    pub grid: Grid<Item>,
    /// What it is kept under, if it is kept.
    pub key: Option<String>,
    /// The scene whose hold it is one of.
    pub hold: Option<Entity>,
}

impl Store {
    pub fn new(name: &str, width: u16, height: u16) -> Self {
        Self {
            name: name.to_owned(),
            grid: Grid::new(width, height),
            key: None,
            hold: None,
        }
    }
}

/// The store open beside the bag.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opened(pub Option<Entity>);

/// Each store: where it stands and whose hold it is in.
pub type Spots = Vec<(Entity, Vec3, Option<Entity>)>;

/// Whether `store` can be opened from `from`: it is in reach, or one of its
/// hold is near.
pub fn reaches(from: Vec3, store: Entity, spots: &Spots) -> bool {
    let Some(&(_, at, hold)) = spots.iter().find(|(entity, ..)| *entity == store) else {
        return false;
    };
    at.distance(from) <= REACH
        || hold.is_some_and(|hold| {
            spots
                .iter()
                .any(|(_, at, of)| *of == Some(hold) && at.distance(from) <= HOLD)
        })
}

fn spots(stores: &Query<(Entity, &GlobalTransform, &Store)>) -> Spots {
    stores
        .iter()
        .map(|(entity, at, store)| (entity, at.translation(), store.hold))
        .collect()
}

/// A picked store clicked again, or the bag opened with one picked, is
/// opened if it is near.
fn opened(
    mut clicks: MessageReader<Clicked>,
    mut open: ResMut<Open>,
    mut opened: ResMut<Opened>,
    player: Query<&GlobalTransform, With<Player>>,
    stores: Query<(Entity, &GlobalTransform, &Store)>,
    picked: Query<Entity, (With<Store>, With<Selected>)>,
) {
    let again: Vec<Entity> = clicks
        .read()
        .filter(|click| click.again)
        .map(|click| click.entity)
        .collect();
    let asked = open.is_changed() && open.0 && opened.0.is_none();
    if again.is_empty() && !asked {
        return;
    }
    let Ok(from) = player.single() else {
        return;
    };
    let spots = spots(&stores);
    let reachable = |entity: Entity| reaches(from.translation(), entity, &spots);
    if let Some(store) = again.into_iter().find(|entity| reachable(*entity)) {
        open.0 = true;
        opened.0 = Some(store);
        return;
    }
    if asked {
        opened.0 = picked.iter().find(|entity| reachable(*entity));
    }
}

/// `RENTEARTH_HOLD`: the nearest store in reach opened and picked, once.
fn shown(
    mut commands: Commands,
    mut open: ResMut<Open>,
    mut opened: ResMut<Opened>,
    player: Query<&GlobalTransform, With<Player>>,
    stores: Query<(Entity, &GlobalTransform, &Store)>,
    mut done: Local<bool>,
) {
    if *done || !crate::base::dev::set("RENTEARTH_HOLD") {
        return;
    }
    let Ok(from) = player.single() else {
        return;
    };
    let spots = spots(&stores);
    let near = (spots.iter())
        .filter(|(each, ..)| reaches(from.translation(), *each, &spots))
        .min_by(|a, b| {
            let off = |at: Vec3| at.distance(from.translation());
            off(a.1).total_cmp(&off(b.1))
        });
    if let Some(&(store, ..)) = near {
        *done = true;
        info!(
            "storage: {} opened for a shot",
            stores.get(store).map_or("", |s| s.2.name.as_str())
        );
        open.0 = true;
        opened.0 = Some(store);
        commands.entity(store).insert(Selected);
    }
}

/// Shut with the bag, or once it is gone or left behind.
fn left_behind(
    open: Res<Open>,
    mut opened: ResMut<Opened>,
    player: Query<&GlobalTransform, With<Player>>,
    stores: Query<(Entity, &GlobalTransform, &Store)>,
) {
    let Some(store) = opened.0 else {
        return;
    };
    let there = player
        .single()
        .is_ok_and(|from| reaches(from.translation(), store, &spots(&stores)));
    if !open.0 || !there {
        opened.0 = None;
    }
}

/// The kit's crates, as their scenes place them, made stores of the scene's
/// hold, as their itemdb rows say: what was kept of each, or what it is first
/// found with.
fn stocked(
    mut commands: Commands,
    saved: Res<Saved>,
    defs: Option<Res<ItemDefs>>,
    placed: Query<(Entity, &Placed, &Transform, &ChildOf), Added<Placed>>,
    names: Query<&Name>,
    mut numbered: Local<HashMap<(Entity, &'static str), u32>>,
) {
    let Some(defs) = defs else {
        return;
    };
    let mut found: Vec<_> = placed
        .iter()
        .filter(|(_, placed, ..)| placed.piece.starts_with(CRATE))
        .map(|(entity, placed, at, parent)| {
            let scene = names.get(parent.parent()).map_or("world", Name::as_str);
            let t = at.translation;
            let key = format!("{scene}/{}@{:.1},{:.1},{:.1}", placed.piece, t.x, t.y, t.z);
            let row = match placed.piece.contains("circular") {
                true => CANISTER_ROW,
                false => CRATE_ROW,
            };
            (key, entity, parent.parent(), row)
        })
        .collect();
    found.sort();
    if !found.is_empty() {
        info!("storage: {} crates made stores", found.len());
    }
    for (key, entity, hold, row) in found {
        let Some(def) = defs.get(row) else {
            warn!("storage: no itemdb row {row}");
            continue;
        };
        let (w, h) = def.holds.unwrap_or((4, 4));
        let nth = numbered.entry((hold, row)).or_default();
        *nth += 1;
        let grid = saved
            .grid(&key, &defs)
            .filter(|grid| (grid.width(), grid.height()) == (w, h))
            .unwrap_or_else(|| found_with(&key, def, &defs));
        commands.entity(entity).insert(Store {
            name: format!("{} {nth}", def.name),
            grid,
            key: Some(key),
            hold: Some(hold),
        });
    }
}

/// What a container is first found with, by its row's chances: the same
/// each time for the same `key`.
fn found_with(key: &str, def: &ItemDef, defs: &ItemDefs) -> Grid<Item> {
    let (w, h) = def.holds.unwrap_or((4, 4));
    let mut grid = Grid::new(w, h);
    let mut seed = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, b| {
        (hash ^ b as u64).wrapping_mul(0x100_0000_01b3)
    });
    let mut next = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 40) as u32
    };
    for (kind, most, chance) in &def.found_with {
        let roll = next() as f32 / (1u32 << 24) as f32;
        if roll >= *chance || defs.get(kind).is_none() {
            continue;
        }
        let count = 1 + next() % most.max(&1);
        let _ = stow_in(&mut grid, Item::many(kind, count), defs);
    }
    grid
}

fn contents(grid: &Grid<Item>) -> GridContents {
    GridContents {
        width: grid.width() as i32,
        height: grid.height() as i32,
        placed: grid
            .iter()
            .map(|(_, p)| GridPlacement {
                item: Some(held(&p.item)),
                x: p.x as i32,
                y: p.y as i32,
                turned: p.turned,
            })
            .collect(),
    }
}

fn held(item: &Item) -> HeldItem {
    HeldItem {
        item_ref: item.key.clone(),
        count: item.count,
        wear: item.wear,
        tier: item.tier as u32,
        of_ref: item.of.clone(),
    }
}

fn item(held: &HeldItem) -> Item {
    Item {
        key: held.item_ref.clone(),
        count: held.count.max(1),
        wear: held.wear,
        tier: held.tier.min(u8::MAX as u32) as u8,
        of: held.of_ref.clone(),
    }
}

/// A kept grid laid out again; what no longer fits where it lay goes
/// wherever it fits.
fn grid(kept: &GridContents, defs: &ItemDefs) -> Grid<Item> {
    let side = |n: i32| n.clamp(1, u16::MAX as i32) as u16;
    let mut grid = Grid::new(side(kept.width), side(kept.height));
    for placed in &kept.placed {
        let Some(held) = &placed.item else {
            continue;
        };
        let item = item(held);
        let footprint = defs.footprint(&item);
        let (x, y) = (placed.x.max(0) as u16, placed.y.max(0) as u16);
        if let Err((_, item)) = grid.place(item, footprint, x, y, placed.turned) {
            let _ = stow_in(&mut grid, item, defs);
        }
    }
    grid
}

/// What the stores, the bag and the gear held when last kept, and where.
#[derive(Resource, Default)]
pub struct Saved {
    kept: ItemsKept,
    settle: Option<f32>,
}

impl Saved {
    fn found() -> Self {
        Self::of(crate::base::save::read(KEPT_AS, Some("save")).unwrap_or_default())
    }

    fn of(kept: ItemsKept) -> Self {
        Self { kept, settle: None }
    }

    fn grid(&self, key: &str, defs: &ItemDefs) -> Option<Grid<Item>> {
        self.kept.grids.get(key).map(|kept| grid(kept, defs))
    }

    /// The player's bag as it was kept.
    pub fn bag(&self, defs: &ItemDefs) -> Option<Bag> {
        self.grid(BAG_KEY, defs)
            .filter(|grid| (grid.width(), grid.height()) == BAG)
            .map(Bag)
    }

    /// The player's gear as it was kept.
    pub fn worn(&self) -> Option<Equipment> {
        let worn = self.kept.worn.as_ref()?;
        let by_slot =
            (worn.by_slot.iter()).filter_map(|(slot, held)| Some((Slot::named(slot)?, item(held))));
        Some(Equipment(by_slot.collect()))
    }
}

/// The save's file for what the stores, the bag and the gear hold.
const KEPT_AS: &str = "items";

/// What changed is kept, written off the frame once changes settle, and at
/// once as the game closes.
fn keep(
    time: Res<Time<Real>>,
    mut saved: ResMut<Saved>,
    mut exits: MessageReader<AppExit>,
    stores: Query<&Store, Changed<Store>>,
    bag: Query<&Bag, (With<Player>, Changed<Bag>)>,
    worn: Query<&Equipment, (With<Player>, Changed<Equipment>)>,
) {
    let closing = exits.read().next().is_some();
    let mut changed = false;
    for store in &stores {
        if let Some(key) = &store.key {
            saved.kept.grids.insert(key.clone(), contents(&store.grid));
            changed = true;
        }
    }
    if let Ok(bag) = bag.single() {
        saved
            .kept
            .grids
            .insert(BAG_KEY.to_owned(), contents(&bag.0));
        changed = true;
    }
    if let Ok(worn) = worn.single() {
        let by_slot = (worn.0.iter()).map(|(slot, item)| (slot.name().to_owned(), held(item)));
        saved.kept.worn = Some(WornKept {
            by_slot: by_slot.collect(),
        });
        changed = true;
    }
    if changed {
        saved.settle = Some(SETTLE);
    }
    let Some(left) = saved.settle.map(|left| left - time.delta_secs()) else {
        return;
    };
    if left > 0.0 && !closing {
        saved.settle = Some(left);
        return;
    }
    saved.settle = None;
    if crate::base::save::folder().is_some() {
        let kept = saved.kept.clone();
        match closing {
            true => crate::base::save::write(KEPT_AS, &kept),
            false => bevy::tasks::IoTaskPool::get()
                .spawn(async move { crate::base::save::write(KEPT_AS, &kept) })
                .detach(),
        }
    }
}

/// What a picked store's meshes wore before they glowed.
#[derive(Component)]
struct Unlit(Vec<(Entity, Handle<StandardMaterial>)>);

/// A picked store glows, its own mesh and those of the model under it.
fn lit(
    event: On<Add<Selected>>,
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stores: Query<(), With<Store>>,
    children: Query<&Children>,
    worn: Query<&MeshMaterial3d<StandardMaterial>>,
) {
    let store = event.entity;
    if !stores.contains(store) {
        return;
    }
    let mut glowing: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>> = HashMap::new();
    let mut was = Vec::new();
    for each in std::iter::once(store).chain(children.iter_descendants(store)) {
        let Ok(material) = worn.get(each) else {
            continue;
        };
        let id = material.0.id();
        let lit = match glowing.get(&id) {
            Some(lit) => lit.clone(),
            None => {
                let Some(mut glows) = materials.get(id).cloned() else {
                    continue;
                };
                glows.emissive = GLOW;
                let lit = materials.add(glows);
                glowing.insert(id, lit.clone());
                lit
            }
        };
        was.push((each, material.0.clone()));
        commands.entity(each).try_insert(MeshMaterial3d(lit));
    }
    commands.entity(store).try_insert(Unlit(was));
}

fn unlit(event: On<Remove<Selected>>, mut commands: Commands, unlit: Query<&Unlit>) {
    let Ok(Unlit(was)) = unlit.get(event.entity) else {
        return;
    };
    for (each, material) in was {
        commands
            .entity(*each)
            .try_insert(MeshMaterial3d(material.clone()));
    }
    commands.entity(event.entity).try_remove::<Unlit>();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_message::<Clicked>()
            .init_resource::<Open>()
            .init_resource::<Opened>()
            .add_systems(Update, (opened, left_behind).chain());
        let player = app
            .world_mut()
            .spawn((Player, GlobalTransform::IDENTITY))
            .id();
        let store = app
            .world_mut()
            .spawn((
                Store::new("Crate", 6, 4),
                GlobalTransform::from_xyz(2.0, 0.0, 0.0),
            ))
            .id();
        app.update();
        (app, player, store)
    }

    fn click(app: &mut App, entity: Entity, again: bool) {
        app.world_mut().write_message(Clicked { entity, again });
        app.update();
    }

    #[test]
    fn a_store_is_picked_like_a_figure_and_drawn_without_its_ring() {
        let (app, _, store) = app();
        assert!(app.world().get::<Targetable>(store).is_some());
        assert!(app.world().get::<Unringed>(store).is_some());
    }

    #[test]
    fn a_picked_store_clicked_again_opens_with_the_bag() {
        let (mut app, _, store) = app();
        click(&mut app, store, false);
        assert_eq!(app.world().resource::<Opened>().0, None);
        click(&mut app, store, true);
        assert_eq!(app.world().resource::<Opened>().0, Some(store));
        assert!(app.world().resource::<Open>().0);
    }

    #[test]
    fn a_store_out_of_reach_does_not_open_and_one_left_behind_shuts() {
        let (mut app, player, store) = app();
        app.world_mut()
            .entity_mut(player)
            .insert(GlobalTransform::from_xyz(-10.0, 0.0, 0.0));
        click(&mut app, store, true);
        assert_eq!(app.world().resource::<Opened>().0, None);
        app.world_mut()
            .entity_mut(player)
            .insert(GlobalTransform::IDENTITY);
        click(&mut app, store, true);
        assert_eq!(app.world().resource::<Opened>().0, Some(store));
        app.world_mut()
            .entity_mut(player)
            .insert(GlobalTransform::from_xyz(-10.0, 0.0, 0.0));
        app.update();
        assert_eq!(app.world().resource::<Opened>().0, None);
    }

    #[test]
    fn the_bag_opened_with_a_store_picked_opens_it_too() {
        let (mut app, _, store) = app();
        app.world_mut().entity_mut(store).insert(Selected);
        app.world_mut().resource_mut::<Open>().0 = true;
        app.update();
        assert_eq!(app.world().resource::<Opened>().0, Some(store));
        app.world_mut().resource_mut::<Open>().0 = false;
        app.update();
        assert_eq!(app.world().resource::<Opened>().0, None);
    }

    #[test]
    fn a_store_of_a_hold_opens_from_near_any_of_it() {
        let hold = Entity::from_raw_u32(7).unwrap();
        let far = Entity::from_raw_u32(8).unwrap();
        let near = Entity::from_raw_u32(9).unwrap();
        let spots: Spots = vec![
            (far, Vec3::new(20.0, 0.0, 0.0), Some(hold)),
            (near, Vec3::new(4.0, 0.0, 0.0), Some(hold)),
        ];
        assert!(reaches(Vec3::ZERO, far, &spots), "through its hold");
        let alone: Spots = vec![(far, Vec3::new(20.0, 0.0, 0.0), None)];
        assert!(!reaches(Vec3::ZERO, far, &alone));
    }

    #[test]
    fn the_ship_s_crates_are_itemdb_rows_with_a_grid_and_what_they_are_found_with() {
        let defs = ItemDefs::read();
        for row in [CRATE_ROW, CANISTER_ROW] {
            let def = defs
                .get(row)
                .unwrap_or_else(|| panic!("{row} is in the itemdb"));
            assert!(def.holds.is_some(), "{row} holds a grid");
            assert!(!def.found_with.is_empty(), "{row} is found with something");
            for (kind, ..) in &def.found_with {
                assert!(
                    defs.get(kind).is_some(),
                    "{row} is found with {kind}, an item"
                );
            }
        }
    }

    #[test]
    fn a_crate_is_found_with_the_same_things_each_time() {
        let defs = ItemDefs::read();
        let def = defs.get(CRATE_ROW).unwrap();
        let key = "starship/crate__sm_crate_01@1.0,2.0,3.0";
        let laid = |grid: &Grid<Item>| grid.iter().map(|(_, p)| p.item.clone()).collect::<Vec<_>>();
        assert_eq!(
            laid(&found_with(key, def, &defs)),
            laid(&found_with(key, def, &defs))
        );
        let some = (0..40)
            .map(|n| found_with(&format!("hold/{n}"), def, &defs))
            .filter(|grid| !grid.is_empty())
            .count();
        assert!(
            some > 0 && some < 40,
            "some crates hold things, not all: {some}"
        );
    }

    #[test]
    fn what_is_kept_is_read_back() {
        let defs = ItemDefs::read();
        let mut kept = ItemsKept::default();
        let mut held_in = Grid::new(6, 4);
        stow_in(&mut held_in, Item::many("bandage", 3), &defs).unwrap();
        stow_in(&mut held_in, Item::new("pickaxe"), &defs).unwrap();
        kept.grids.insert("hold/crate".into(), contents(&held_in));
        let mut bag = Bag::default();
        stow_in(&mut bag.0, Item::new("medkit"), &defs).unwrap();
        kept.grids.insert(BAG_KEY.into(), contents(&bag.0));
        kept.worn = Some(WornKept {
            by_slot: [("head".to_owned(), held(&Item::new("crest-helmet")))].into(),
        });
        let text = kbve_proto::json::to_value(&kept).unwrap().to_string();
        let saved = Saved::of(kbve_proto::json::from_str(&text).unwrap());
        let again = saved.grid("hold/crate", &defs).unwrap();
        let laid = |grid: &Grid<Item>| {
            let mut all: Vec<_> = grid
                .iter()
                .map(|(_, p)| (p.item.clone(), p.x, p.y, p.turned))
                .collect();
            all.sort_by(|a, b| a.0.key.cmp(&b.0.key));
            all
        };
        assert_eq!(laid(&again), laid(&held_in), "laid where it lay");
        assert!(
            saved
                .bag(&defs)
                .unwrap()
                .0
                .find(|i| i.key == "medkit")
                .is_some()
        );
        let worn = saved.worn().unwrap();
        assert_eq!(
            worn.0.get(&Slot::Head).map(|i| i.key.as_str()),
            Some("crest-helmet")
        );
    }

    #[test]
    fn whose_an_item_is_survives_a_save() {
        let mine = Item {
            of: Some("npc-a".into()),
            ..Item::new("medkit")
        };
        let text = kbve_proto::json::to_value(&held(&mine))
            .unwrap()
            .to_string();
        let back: HeldItem = kbve_proto::json::from_str(&text).unwrap();
        assert_eq!(item(&back), mine);
        assert_eq!(item(&held(&Item::new("medkit"))).of, None);
    }
}
