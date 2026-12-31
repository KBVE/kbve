//! Every structure, house, tower, door and flag.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once};
use bevy_tasker::SpawnedTask;
use rareicon_world::WorldTime;
use rareicon_world::faction::factions;
use rareicon_world::generated::FIRST_HOUSE;
use rareicon_world::great_doors::{self, Kind};
use rareicon_world::settlement::{self, BuildingRow};
use rareicon_world::structures::{self, House, Portcullis, STOREY, Structure};
use rareicon_world::transport::airship::DOCK_TOWER;

use crate::front::Way;
use crate::iso::{Floored, Nearer};
use crate::museum::{Exhibit, Hall, Shown, Wing, plinth};
use crate::scenery::built::{self, Apart, KitSprites};
use crate::scenery::flag::{self, Flags};
use crate::scenery::kit_material::KitMaterial;
use crate::scenery::lift;
use crate::world::chunk::TILE_SIZE;

/// Seconds a frame stepped while paused moves a door on.
const FRAME: f32 = 1.0 / 60.0;

pub struct BuildsPlugin;

impl Plugin for BuildsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Raising>()
            .add_systems(OnEnter(Way::Museum), stand)
            .add_systems(OnExit(Way::Museum), forget)
            .add_systems(
                Update,
                (raise, pace, swing, draw_up, ride)
                    .chain()
                    .run_if(crate::museum::open),
            );
    }
}

/// What a plinth shows, by its place in the table it is drawn from.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    /// A row of `settlement::buildings`, its doors and portcullises hung, and
    /// a dock tower's shafts with it.
    Row(usize),
    /// A town gate of `great_doors::doors`: its leaves alone, since the run
    /// it hangs in is its town's ring and no building.
    Gate(usize),
    /// A faction's banner on its staff.
    Banner(usize),
}

#[derive(Clone, Debug, PartialEq)]
struct Stand {
    shows: Shows,
    name: String,
    slug: String,
}

/// Every plinth of the wing, west to east: each building a row can raise,
/// the first town gate hung with leaves, and every faction's banner.
fn stands() -> Vec<Stand> {
    let rows = settlement::buildings()
        .iter()
        .enumerate()
        .filter(|(_, row)| row.plan().is_ok())
        .map(|(at, row)| Stand {
            shows: Shows::Row(at),
            name: row.name.clone(),
            slug: row.slug.clone(),
        });
    let gate = great_doors::doors()
        .iter()
        .position(|door| door.kind == Kind::Leaves)
        .map(|at| Stand {
            shows: Shows::Gate(at),
            name: "Town gate".to_string(),
            slug: "great-door".to_string(),
        });
    let banners = factions().iter().enumerate().map(|(at, faction)| Stand {
        shows: Shows::Banner(at),
        name: format!("{} banner", faction.name),
        slug: faction.slug.clone(),
    });
    rows.chain(gate).chain(banners).collect()
}

/// `row` raised on plinth `n`, its plan's middle on the plinth. Numbered from
/// the top of the baked houses' numbers down, clear of any the rows give.
fn house(row: &'static BuildingRow, n: usize) -> Option<House> {
    let plan = row.plan().ok()?;
    let feet = (plinth(Wing::Builds, n) / TILE_SIZE as f32)
        .floor()
        .as_ivec2();
    Some(House {
        id: FIRST_HOUSE - 1 - n as u16,
        corner: feet - plan.size() / 2,
        plan,
    })
}

/// The tower a dock tower's row stands for, as `airship::baked_docks` stands
/// one on its lot.
fn tower(row: &BuildingRow, house: &House) -> Option<Structure> {
    if !row.slug.starts_with(DOCK_TOWER) {
        return None;
    }
    let half = row.size.as_vec2() / 2.0;
    let even = |half: f32| if half.fract() == 0.0 { 0.5 } else { 0.0 };
    let middle = house.corner.as_vec2() + half - Vec2::new(even(half.x), even(half.y));
    Some(Structure {
        stands: middle * TILE_SIZE as f32,
        half,
    })
}

/// What a plinth's exhibit is built of, raised on a worker.
struct Raised {
    n: usize,
    ground: f32,
    meshes: Vec<Mesh>,
    house: Option<House>,
    tower: Option<Structure>,
    portcullises: Vec<(Portcullis, Mesh)>,
}

fn raise_all(apart: &Apart, wanted: &[(usize, Shows)], ground: f32) -> Vec<Raised> {
    wanted
        .iter()
        .map(|&(n, shows)| {
            let row = match shows {
                Shows::Row(at) => settlement::buildings().get(at),
                Shows::Gate(_) | Shows::Banner(_) => None,
            };
            let Some((row, house)) = row.and_then(|row| Some((row, house(row, n)?))) else {
                return Raised {
                    n,
                    ground,
                    meshes: Vec::new(),
                    house: None,
                    tower: None,
                    portcullises: Vec::new(),
                };
            };
            let tower = tower(row, &house);
            let meshes = apart.house(&house, tower.as_ref().map(|tower| (n, tower)), ground);
            let portcullises = house
                .plan
                .portcullises()
                .into_iter()
                .map(|hung| {
                    let by = hung.lifted_by(0.0);
                    (hung, apart.portcullis(&house, hung, by, ground))
                })
                .collect();
            Raised {
                n,
                ground,
                meshes,
                house: Some(house),
                tower,
                portcullises,
            }
        })
        .collect()
}

#[derive(Resource, Default)]
struct Raising {
    apart: Option<Apart>,
    task: Option<SpawnedTask<Result<Vec<Raised>, IVec2>>>,
    done: bool,
}

/// How far a door is open, as the world's leaves are.
#[derive(Component)]
struct Swung {
    exhibit: Entity,
    hinge: Vec2,
    from_hinge: Vec2,
    swung: f32,
}

/// A portcullis and how far it is drawn up, laid again only as that moves.
#[derive(Component)]
struct Lifting {
    exhibit: Entity,
    house: House,
    hung: Portcullis,
    lifted: f32,
    laid: f32,
    on: f32,
}

/// A piece of a dock tower's lift car, ridden on its exhibit's own clock
/// rather than the world's, so the panel's pace and pause carry it.
#[derive(Component)]
struct Riding {
    exhibit: Entity,
    which: usize,
    on: f32,
    elapsed: f64,
}

/// Seconds of play an exhibit moved on this frame.
#[derive(Component, Default)]
struct Paced(f32);

fn stand(mut commands: Commands) {
    for (n, stand) in stands().into_iter().enumerate() {
        let shown = match stand.shows {
            Shows::Banner(_) => Shown::still(),
            Shows::Row(_) | Shows::Gate(_) => Shown::turning(1, ["shut", "open"]),
        };
        commands.spawn((
            Exhibit {
                wing: Wing::Builds,
                n,
                name: stand.name,
                slug: stand.slug,
                sheet: built::ATLAS.to_string(),
            },
            shown,
            stand.shows,
            Paced::default(),
            Hall,
            Transform::from_translation(plinth(Wing::Builds, n).extend(0.0)),
            Visibility::default(),
        ));
    }
}

fn forget(mut raising: ResMut<Raising>) {
    *raising = Raising::default();
}

/// Every plinth's exhibit raised off the frame once the kit is in, and put up
/// once it is done.
#[allow(clippy::too_many_arguments)]
fn raise(
    mut commands: Commands,
    mut raising: ResMut<Raising>,
    kit: KitSprites,
    images: Res<Assets<Image>>,
    flags: Option<Res<Flags>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<KitMaterial>>,
    stood: Query<(Entity, &Exhibit, &Shows)>,
) {
    if raising.done {
        return;
    }
    let Some(task) = raising.task.as_mut() else {
        let Some(apart) = raising.apart.clone().or_else(|| kit.apart(&images)) else {
            return;
        };
        let wanted: Vec<(usize, Shows)> =
            stood.iter().map(|(_, at, shows)| (at.n, *shows)).collect();
        let Some(ground) = crate::museum::floor().filter(|_| !wanted.is_empty()) else {
            return;
        };
        let worker = apart.clone();
        raising.apart = Some(apart);
        raising.task = Some(bevy_tasker::spawn(async move {
            rareicon_world::settle::network::building_whole(|| raise_all(&worker, &wanted, ground))
        }));
        return;
    };
    let (Some(atlas), Some(flags)) = (kit.atlas(), flags) else {
        return;
    };
    let Some(done) = block_on(poll_once(task)) else {
        return;
    };
    raising.task = None;
    // A province another worker was laying out went without: raised again
    // next frame, as the world's are.
    let Ok(raised) = done else {
        return;
    };
    raising.done = true;
    // Its own, so the world's cutaway round a player never cuts an exhibit.
    let material = materials.add(KitMaterial::new(atlas));
    let roots: HashMap<usize, (Entity, Shows)> = stood
        .iter()
        .map(|(entity, at, shows)| (at.n, (entity, *shows)))
        .collect();
    for raised in raised {
        let Some(&(exhibit, shows)) = roots.get(&raised.n) else {
            continue;
        };
        for mesh in raised.meshes {
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                Hall,
            ));
        }
        for (hung, mesh) in raised.portcullises {
            let Some(house) = raised.house else {
                continue;
            };
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                // Taller let down than drawn up, as the world's.
                NoFrustumCulling,
                Lifting {
                    exhibit,
                    house,
                    hung,
                    lifted: 0.0,
                    laid: hung.lifted_by(0.0),
                    on: raised.ground,
                },
                Hall,
            ));
        }
        if let Some(tower) = raised.tower {
            let piece = |name: &str| {
                let (sprite, anchor) = kit.sprite(name)?;
                Some((sprite, anchor, kit.lies(name)))
            };
            let building = built::FIRST_TOWER + raised.n as u32;
            for (car, which) in lift::cars(&mut commands, &tower, building, piece) {
                commands.entity(car).insert((
                    Riding {
                        exhibit,
                        which,
                        on: raised.ground,
                        elapsed: 0.0,
                    },
                    Floored(raised.ground),
                    Nearer(0.0),
                    Hall,
                ));
            }
        }
        // Each leaf on its storey's floor: the world stands an upstairs leaf
        // on the house it is hung in, which its survey has never heard of here.
        let leaves: Vec<(&str, Vec2, Vec2, f32)> = match (shows, raised.house) {
            (Shows::Row(_), Some(house)) => {
                rareicon_world::access::doors(house.id, house.corner, house.plan)
                    .map(|door| {
                        let (piece, hinge, middle) = built::house_leaf(door.hung);
                        (piece, hinge, middle, f32::from(door.storey) * STOREY)
                    })
                    .collect()
            }
            (Shows::Gate(at), _) => great_doors::doors().get(at).map_or(Vec::new(), |door| {
                let (low, high) = door.bounds();
                let moved = plinth(Wing::Builds, raised.n) - (low + high) / 2.0;
                let (piece, leaves) = built::great_leaves(door);
                leaves
                    .into_iter()
                    .map(|(middle, hinge)| (piece, hinge + moved, middle + moved, 0.0))
                    .collect()
            }),
            _ => Vec::new(),
        };
        for (piece, hinge, middle, up) in leaves {
            let Some((sprite, anchor)) = kit.sprite(piece) else {
                continue;
            };
            commands.spawn((
                Swung {
                    exhibit,
                    hinge,
                    from_hinge: middle - hinge,
                    swung: 0.0,
                },
                sprite,
                anchor,
                Transform::from_translation(middle.extend(0.0)),
                Floored(raised.ground + up),
                Hall,
            ));
        }
        if let Shows::Banner(at) = shows
            && let Some(faction) = factions().get(at)
        {
            let feet = plinth(Wing::Builds, raised.n);
            if let Some((sprite, anchor)) = kit.sprite(flag::STAFF) {
                commands.spawn((
                    sprite,
                    anchor,
                    Transform::from_translation(feet.extend(0.0)),
                    Floored(raised.ground),
                    Hall,
                ));
            }
            if let Some((card, painted)) =
                flags.banner(feet / TILE_SIZE as f32, raised.ground, faction.id)
            {
                commands.spawn((
                    Mesh3d(meshes.add(card)),
                    MeshMaterial3d(painted),
                    Transform::default(),
                    Hall,
                ));
            }
        }
    }
}

/// Seconds of play `delta` is for an exhibit shown as `shown`: none while
/// paused but a frame for each step asked, which it spends.
pub(super) fn played(shown: &mut Mut<Shown>, delta: f32) -> f32 {
    if !shown.paused {
        return delta * shown.speed;
    }
    if shown.step == 0 {
        return 0.0;
    }
    shown.step -= 1;
    FRAME
}

fn pace(time: Res<Time>, mut exhibits: Query<(&mut Shown, &mut Paced)>) {
    for (mut shown, mut paced) in &mut exhibits {
        let played = played(&mut shown, time.delta_secs());
        if paced.0 != played {
            paced.0 = played;
        }
    }
}

/// Whether `shown` asks for its doors open.
fn opened(shown: &Shown) -> f32 {
    match shown.clip_name() == Some("open") {
        true => 1.0,
        false => 0.0,
    }
}

/// `was` moved toward `wanted` by `step`, not past it.
fn toward(was: f32, wanted: f32, step: f32) -> f32 {
    match wanted > was {
        true => (was + step).min(wanted),
        false => (was - step).max(wanted),
    }
}

fn swing(exhibits: Query<(&Shown, &Paced)>, mut leaves: Query<(&mut Swung, &mut Transform)>) {
    for (mut leaf, mut at) in &mut leaves {
        let Ok((shown, paced)) = exhibits.get(leaf.exhibit) else {
            continue;
        };
        let swung = toward(leaf.swung, opened(shown), paced.0 / built::SWINGS_FOR);
        if swung == leaf.swung {
            continue;
        }
        leaf.swung = swung;
        let (middle, width) = built::leaf_at(leaf.hinge, leaf.from_hinge, swung);
        at.translation = middle.extend(at.translation.z);
        at.scale.x = width;
    }
}

fn draw_up(
    raising: Res<Raising>,
    exhibits: Query<(&Shown, &Paced)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut portcullises: Query<(&mut Lifting, &Mesh3d)>,
) {
    let Some(apart) = raising.apart.as_ref() else {
        return;
    };
    for (mut lifting, mesh) in &mut portcullises {
        let Ok((shown, paced)) = exhibits.get(lifting.exhibit) else {
            continue;
        };
        let lifted = toward(lifting.lifted, opened(shown), paced.0 / built::LIFTS_FOR);
        if lifted == lifting.lifted {
            continue;
        }
        lifting.lifted = lifted;
        let by = lifting.hung.lifted_by(lifted);
        if lifting.laid == by {
            continue;
        }
        lifting.laid = by;
        let laid = apart.portcullis(&lifting.house, lifting.hung, by, lifting.on);
        if let Some(mut made) = meshes.get_mut(&mesh.0) {
            *made = laid;
        }
    }
}

/// Each car ridden as far as its exhibit has played: up and down its shaft by
/// the world's own timetable, and sunk toward its foot as the world's are.
fn ride(exhibits: Query<&Paced>, mut cars: Query<(&mut Riding, &mut Floored, &mut Nearer)>) {
    for (mut car, mut floored, mut nearer) in &mut cars {
        let Ok(paced) = exhibits.get(car.exhibit) else {
            continue;
        };
        car.elapsed += f64::from(paced.0);
        let up = structures::car_floor_of(
            WorldTime {
                elapsed: car.elapsed,
            },
            car.which,
        );
        floored.set_if_neq(Floored(car.on + up));
        if nearer.0 != lift::sunk(up) {
            nearer.0 = lift::sunk(up);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_with_a_plan_stands_once() {
        let all = stands();
        let rows: Vec<usize> = all
            .iter()
            .filter_map(|stand| match stand.shows {
                Shows::Row(at) => Some(at),
                _ => None,
            })
            .collect();
        let raisable = settlement::buildings()
            .iter()
            .filter(|row| row.plan().is_ok())
            .count();
        assert_eq!(rows.len(), raisable);
        let mut unique = rows.clone();
        unique.dedup();
        assert_eq!(unique, rows);
        assert!(rows.len() > 1);
    }

    #[test]
    fn every_faction_flies_a_banner_and_a_gate_swings() {
        let all = stands();
        let banners = all
            .iter()
            .filter(|stand| matches!(stand.shows, Shows::Banner(_)))
            .count();
        assert_eq!(banners, factions().len());
        assert_eq!(
            all.iter()
                .filter(|stand| matches!(stand.shows, Shows::Gate(_)))
                .count(),
            1
        );
    }

    #[test]
    fn a_house_stands_on_its_own_plinth_and_numbers_apart() {
        let rows = settlement::buildings();
        let (at, row) = rows
            .iter()
            .enumerate()
            .find(|(_, row)| row.plan().is_ok())
            .expect("a raisable row");
        let raised = house(row, at).expect("a house");
        let middle =
            (raised.corner.as_vec2() + raised.plan.size().as_vec2() / 2.0) * TILE_SIZE as f32;
        assert!(middle.distance(plinth(Wing::Builds, at)) <= TILE_SIZE as f32);
        assert!(raised.id < FIRST_HOUSE);
        assert!(
            settlement::standing().all(|standing| standing.house != raised.id),
            "house {} is a row's",
            raised.id
        );
    }

    #[test]
    fn a_step_while_paused_plays_one_frame() {
        let mut app = App::new();
        let exhibit = app
            .world_mut()
            .spawn(Shown {
                paused: true,
                step: 2,
                ..Shown::turning(1, ["shut", "open"])
            })
            .id();
        let mut world = app.world_mut().entity_mut(exhibit);
        let mut shown = world.get_mut::<Shown>().expect("shown");
        assert_eq!(played(&mut shown, 0.5), FRAME);
        assert_eq!(played(&mut shown, 0.5), FRAME);
        assert_eq!(played(&mut shown, 0.5), 0.0);
        shown.paused = false;
        shown.speed = 2.0;
        assert_eq!(played(&mut shown, 0.5), 1.0);
    }

    #[test]
    fn a_dock_tower_has_its_lift_and_some_house_a_door_upstairs() {
        let all = stands();
        let rows = all.iter().filter_map(|stand| match stand.shows {
            Shows::Row(at) => Some(&settlement::buildings()[at]),
            _ => None,
        });
        let (mut towers, mut upstairs) = (0, 0);
        for (n, row) in rows.enumerate() {
            let house = house(row, n).expect("a house");
            towers += usize::from(tower(row, &house).is_some());
            upstairs += rareicon_world::access::doors(house.id, house.corner, house.plan)
                .filter(|door| door.storey > 0)
                .count();
        }
        assert!(towers > 0, "no dock tower stands");
        assert!(upstairs > 0, "no door hangs upstairs");
    }

    #[test]
    fn a_car_rides_its_exhibit_s_clock_and_stops_when_it_is_paused() {
        let mut app = App::new();
        app.add_systems(Update, ride);
        let halfway = structures::CAR_WAITS + structures::CAR_RIDES / 2.0;
        let exhibit = app.world_mut().spawn(Paced(halfway as f32)).id();
        let car = app
            .world_mut()
            .spawn((
                Riding {
                    exhibit,
                    which: 0,
                    on: 1.0,
                    elapsed: 0.0,
                },
                Floored(1.0),
                Nearer(0.0),
            ))
            .id();
        app.update();
        let up = app.world().get::<Floored>(car).expect("floored").0 - 1.0;
        assert!(up > 0.0 && up < structures::deck_height(), "{up}");
        app.world_mut().get_mut::<Paced>(exhibit).expect("paced").0 = 0.0;
        app.update();
        assert_eq!(
            app.world().get::<Floored>(car).expect("floored").0,
            1.0 + up
        );
    }
}
