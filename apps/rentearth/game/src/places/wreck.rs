//! A starship come down hard in each of Ochre's rich craters
//! (`Land::rich_about`): the Spaceship Kit's hull with its nose in the dust,
//! what it shed behind it, and a light still going on its tail.

use bevy::math::DVec3;
use bevy::prelude::*;

use crate::actors::camera::Eye;
use crate::base::Offload;
use crate::places::scene::{Part, Placement, SceneData, Solidity, pieces, read_at};
use crate::world::planet::Globe;
use crate::world::space::Space;
use crate::world::terrain::height_at;
use crate::world::terrain::land::Round;

const FILE: &str = "ships/spaceship_kit/scene.json";
/// Metres from its crater's middle it lies, of the crater's breadth.
const ASIDE: f64 = 0.22;
/// Metres off it is set down, and past which it is taken up.
const SEEN: f32 = 30_000.0;
const LOST: f32 = 40_000.0;
const LOOKS: f32 = 0.5;

/// The ship's hull where the kit stands it, and how it lies.
const HULL: Vec3 = Vec3::new(5.0741, 3.1986, -0.7002);
const REACTOR: Vec3 = Vec3::new(0.8686, 7.426, -5.9822);

pub struct WreckPlugin;

impl Plugin for WreckPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (lie, scorch, blink));
    }
}

/// On the wreck's root: which crater it lies in.
#[derive(Component)]
struct Wreck(DVec3);

#[derive(Component)]
struct Lamp;

/// What it left, each from its foot: the piece, metres to the side and along
/// from the hull, over the ground, and its turns about x, y and z.
const SHED: [(&str, [f32; 3], [f32; 3]); 17] = [
    (
        "ship_parts__sm_reactor_right__vcabc62",
        [31.0, 2.2, -58.0],
        [0.2, 2.2, 0.5],
    ),
    (
        "ship_parts__sm_back_door",
        [-9.0, 0.3, -31.0],
        [-1.45, 0.5, 0.0],
    ),
    (
        "ship_parts__sm_turret_bottoom",
        [14.0, 0.4, -6.0],
        [0.5, 0.0, 0.9],
    ),
    (
        "ship_parts__sm_turret_top",
        [17.5, 0.5, -11.0],
        [0.3, 1.2, 1.1],
    ),
    (
        "landing_gear__sm_landing_gear_bottom",
        [-13.0, 0.5, -52.0],
        [1.3, 0.8, 0.0],
    ),
    (
        "landing_gear__sm_landing_gear_middle",
        [-14.5, 0.5, -49.0],
        [1.5, 0.2, 0.4],
    ),
    (
        "landing_gear__sm_landing_gear_bottom",
        [9.0, 0.3, -88.0],
        [0.2, 2.0, 1.4],
    ),
    (
        "landing_gear__sm_landing_gear_top_02",
        [5.0, 0.7, -79.0],
        [0.4, 1.0, 2.9],
    ),
    ("gateway__sm_gateway", [3.0, 0.1, -42.0], [0.1, 0.4, 0.0]),
    ("gateway__sm_gateway", [-3.5, 0.1, -66.0], [0.0, 1.9, 0.1]),
    ("crate__sm_crate_01", [-5.0, -0.2, -38.0], [0.1, 0.6, 0.0]),
    ("crate__sm_crate_01", [1.0, -0.3, -46.0], [0.2, 2.3, 0.3]),
    ("crate__sm_crate_02", [-2.0, 0.5, -24.0], [0.0, 0.9, 1.4]),
    ("crate__sm_crate_02", [8.0, -0.1, -53.0], [0.1, 2.9, 0.1]),
    ("crate__sm_crate_03", [-7.0, -0.1, -26.0], [0.0, 0.3, 0.2]),
    (
        "crate__sm_circular_crate_01",
        [-1.0, 0.2, -29.0],
        [1.5, 0.4, 0.0],
    ),
    (
        "crate__sm_circular_crate_01",
        [12.0, 0.0, -35.0],
        [0.0, 0.0, 0.0],
    ),
];

/// The hull, nose down and heeled over.
fn hull() -> Transform {
    Transform::from_xyz(0.0, -0.9, 0.0)
        .with_rotation(Quat::from_rotation_x(0.13) * Quat::from_rotation_z(0.16))
}

fn placed(piece: &str, at: Transform) -> Placement {
    Placement {
        piece: piece.to_string(),
        at,
        tags: Vec::new(),
        visible: true,
        shadow: true,
        collides: true,
    }
}

/// Every piece of it about its foot, `ground` metres up from there at each
/// place to the side and along.
fn placements(ground: impl Fn(Vec2) -> f32) -> Vec<Placement> {
    let hull = hull();
    let mut all = vec![
        placed("ship_parts__sm_space_ship_body_03", hull),
        placed(
            "ship_parts__sm_reactor_left__vcabc62",
            hull * Transform::from_translation(REACTOR - HULL),
        ),
    ];
    for (piece, [x, y, z], [rx, ry, rz]) in SHED {
        let at = Transform::from_xyz(x, ground(Vec2::new(x, z)) + y, z)
            .with_rotation(Quat::from_euler(EulerRot::YXZ, ry, rx, rz));
        all.push(placed(piece, at));
    }
    all
}

/// Where in its crater it lies, out from the planet's middle.
fn spot(crater: &Round) -> DVec3 {
    let side = crater.middle.normalize().any_orthonormal_vector();
    (crater.middle + side * crater.across * ASIDE).normalize() * crater.middle.length()
}

fn foot(globe: &Globe, crater: &Round) -> Option<Transform> {
    let flat = globe.back_ground(globe.centre + spot(crater))?;
    let turn = Quat::from_rotation_y(crater.own as f32 * 40.0 + 0.7);
    let lies = Transform::from_xyz(flat.x, 0.0, flat.z).with_rotation(turn);
    let under = |off: Vec3| height_at(globe, globe.plane(lies.transform_point(off)));
    Some(lies.with_translation(flat.with_y(under(Vec3::ZERO))))
}

/// It is set down as the eye comes over it, and taken up once far off.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn lie(
    mut commands: Commands,
    (time, mut since): (Res<Time<Real>>, Local<f32>),
    globe: Res<Globe>,
    space: Option<Res<Space>>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    wrecks: Query<(Entity, &Wreck, &Transform)>,
    solid: Query<(Entity, &Part)>,
    (hung, holds): (Query<&ChildOf>, Query<&Children>),
    solidity: Option<ResMut<Solidity>>,
    mut kit: Local<Offload<Option<SceneData>>>,
    mut none: Local<bool>,
) {
    *since += time.delta_secs();
    if *since < LOOKS {
        return;
    }
    *since = 0.0;
    let Ok(eye) = eye.single().map(GlobalTransform::translation) else {
        return;
    };
    let dry = globe.body != 0 && !globe.land.sea;
    let out = space.is_some_and(|space| space.at.is_some());
    let near = match dry && !out {
        true => globe.land.rich_about(globe.out_ground(eye) - globe.centre),
        false => None,
    };
    if let Ok((root, wreck, at)) = wrecks.single() {
        let off = at.translation.distance(eye);
        let another = near.is_some_and(|c| c.middle.distance(wreck.0) > 100.0);
        if dry && off < LOST && !(another && off > SEEN) {
            return;
        }
        let mut solidity = solidity;
        for (part, of) in &solid {
            if hung.get(of.0).is_ok_and(|up| up.parent() == root) {
                commands.entity(part).try_despawn();
            }
        }
        if let Some(solidity) = &mut solidity {
            for part in holds.iter_descendants(root) {
                solidity.forget(part);
            }
        }
        commands.entity(root).try_despawn();
        return;
    }
    let Some((crater, at)) = near.and_then(|crater| Some((crater, foot(&globe, &crater)?))) else {
        return;
    };
    if at.translation.distance(eye) > SEEN || *none {
        return;
    }
    let Some(read) = kit.done() else {
        if !kit.busy() {
            kit.start(|| read_at(FILE));
        }
        return;
    };
    let Some(mut kit) = read else {
        *none = true;
        return;
    };
    let placements = placements(|side| {
        let there = at.transform_point(Vec3::new(side.x, 0.0, side.y));
        height_at(&globe, globe.plane(there)) - at.translation.y
    });
    kit.rests = vec![None; placements.len()];
    kit.placements = placements;
    let root = commands
        .spawn((
            Name::new("wreck"),
            Wreck(crater.middle),
            at,
            Visibility::default(),
        ))
        .id();
    pieces::spawn(&mut commands, &assets, &kit, root, at);
    commands.spawn((
        Lamp,
        Mesh3d(meshes.add(Sphere::new(0.28))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(40.0, 9.0, 1.5),
            ..default()
        })),
        PointLight {
            color: Color::srgb(1.0, 0.45, 0.15),
            intensity: 400_000.0,
            range: 60.0,
            ..default()
        },
        hull() * Transform::from_xyz(0.0, 9.3, -8.0),
        ChildOf(root),
    ));
    info!("wreck: lying at {}", at.translation);
}

/// Its pieces burnt and dusted over: the kit's own materials are the flown
/// ship's too.
fn scorch(
    wrecks: Query<(), With<Wreck>>,
    fresh: Query<Entity, (Added<Mesh3d>, Without<Lamp>)>,
    hung: Query<&ChildOf>,
    mut drawn: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut waiting: Local<Vec<Entity>>,
    mut made: Local<
        bevy::platform::collections::HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>,
    >,
) {
    if wrecks.is_empty() {
        waiting.clear();
        made.clear();
        return;
    }
    waiting.extend(
        fresh
            .iter()
            .filter(|&mesh| hung.iter_ancestors(mesh).any(|up| wrecks.contains(up))),
    );
    waiting.retain(|&mesh| {
        let Ok(mut material) = drawn.get_mut(mesh) else {
            return false;
        };
        if let Some(done) = made.get(&material.0.id()) {
            material.0 = done.clone();
            return false;
        }
        let Some(own) = materials.get(&material.0) else {
            return true;
        };
        let was = own.base_color.to_linear();
        let mut burnt = own.clone();
        burnt.base_color =
            LinearRgba::new(was.red * 0.5, was.green * 0.36, was.blue * 0.27, was.alpha).into();
        burnt.metallic *= 0.35;
        burnt.perceptual_roughness = 1.0;
        burnt.emissive = LinearRgba::BLACK;
        let done = materials.add(burnt);
        made.insert(material.0.id(), done.clone());
        made.insert(done.id(), done.clone());
        material.0 = done;
        false
    });
}

fn blink(time: Res<Time>, mut lamps: Query<&mut Visibility, With<Lamp>>) {
    let on = time.elapsed_secs_wrapped() % 1.6 < 0.35;
    for mut seen in &mut lamps {
        seen.set_if_neq(match on {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::space::{ochre_at, ochre_radius};
    use crate::world::terrain::land::OCHRE;

    #[test]
    fn a_wreck_lies_on_the_floor_of_the_crater_a_ship_comes_down_by() {
        let over = ochre_at() - ochre_at().normalize() * (ochre_radius() + 18_000.0);
        let globe = Globe::starter().landing(1, ochre_at(), ochre_radius(), OCHRE, over);
        let crater = globe
            .land
            .rich_about(globe.out(Vec3::ZERO) - globe.centre)
            .expect("a crater");
        let at = foot(&globe, &crater).expect("in this world");
        assert!(at.translation.xz().length() < 8_000.0, "{at:?}");
        assert!(globe.land.rich(spot(&crater)).is_some());
        for part in placements(|side| {
            let there = at.transform_point(Vec3::new(side.x, 0.0, side.y));
            height_at(&globe, globe.plane(there)) - at.translation.y
        }) {
            let stood = at.mul_transform(part.at).translation;
            let ground = height_at(&globe, globe.plane(stood));
            let off = stood.y - ground;
            assert!((-3.0..8.0).contains(&off), "{} {off} m up", part.piece);
        }
    }

    #[test]
    fn its_systems_ask_for_nothing_twice() {
        let mut world = World::new();
        IntoSystem::into_system(lie).initialize(&mut world);
        IntoSystem::into_system(scorch).initialize(&mut world);
        IntoSystem::into_system(blink).initialize(&mut world);
    }

    #[test]
    fn every_piece_of_it_is_the_kit_s() {
        let Some(kit) = read_at(FILE) else {
            return;
        };
        for part in placements(|_| 0.0) {
            assert!(kit.pieces.contains_key(&part.piece), "{}", part.piece);
        }
    }
}
