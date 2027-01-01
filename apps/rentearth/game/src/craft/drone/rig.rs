//! The drone's model loaded, spawned and rigged, its beams' look, and its clips.

use crate::actors::figure::{Figure, Selected};
use crate::actors::people::guard::Fight;
use crate::actors::people::{Ally, Player};
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Foe, Harried};
use crate::combat::shield::Shield;
use crate::craft::ship::Aboard;
use crate::items::storage::Store;
use crate::world::terrain::{SEA, height};
use bevy::gltf::{Gltf, GltfMaterialName};
use bevy::world_serialization::WorldInstanceReady;

use super::*;

/// A shot or its flash, gone once its seconds run out.
#[derive(Component)]
pub(super) struct Fading(pub(super) f32);

/// What thins as it fades: `full` at its `life`'s start, `spent` at its end.
#[derive(Component)]
pub(super) struct Thins {
    pub(super) life: f32,
    pub(super) full: Vec3,
    pub(super) spent: Vec3,
}

/// Whether the model is the glb itself rather than the LFS pointer a fresh
/// clone holds until `git lfs pull` fetches it.
pub(super) fn model_fetched() -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    std::fs::File::open(crate::assets_dir().join(MODEL))
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok_and(|()| &magic == b"glTF")
}

pub(super) fn load(mut commands: Commands, assets: Res<AssetServer>) {
    if !model_fetched() {
        warn!(
            "{MODEL} is missing or an LFS pointer; `git lfs pull -I 'apps/rentearth/game/assets/drones/**' -X ''` \
             fetches it, `bake/export_drone.sh` makes it. No drone until then."
        );
        return;
    }
    commands.insert_resource(Loading(assets.load(MODEL)));
    let at = Vec3::new(0.0, height(0.0, 0.0).max(SEA) + SHOULDER.y, 0.0);
    spawn(&mut commands, &assets, None, at);
}

/// An ally is given a drone of her own.
pub(super) fn issue(
    mut commands: Commands,
    assets: Res<AssetServer>,
    allies: Query<(Entity, &Transform), Added<Ally>>,
) {
    for (ally, at) in &allies {
        if model_fetched() {
            spawn(
                &mut commands,
                &assets,
                Some(ally),
                at.translation + SHOULDER,
            );
        }
    }
}

pub(super) fn spawn(commands: &mut Commands, assets: &AssetServer, ally: Option<Entity>, at: Vec3) {
    let drone = commands
        .spawn((
            Name::new("drone"),
            Drone {
                ally,
                velocity: Vec3::ZERO,
                yaw: std::f32::consts::PI,
                deployed: 0.0,
                armed: 0.0,
                target: None,
                burst: Burst::default(),
                rig: None,
                started: false,
                stowed: false,
                linked: false,
                lost: false,
                down: false,
                landed: false,
                recalled: false,
                fallen_back: false,
                unstruck: CALM,
                dart: None,
                winded: 0.0,
                grudge: None,
                trace: None,
                sign: None,
            },
            // Sized by `refit` to what its frame and its parts give.
            Shield::new(1.0, SHELL),
            Harried::default(),
            Transform::from_translation(at),
            Visibility::default(),
        ))
        .id();
    if let Some((_, vitals)) = Vitals::creature(NPC) {
        commands.entity(drone).insert(vitals);
    }
    commands
        .spawn((
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(MODEL))),
            Transform::default(),
            ChildOf(drone),
        ))
        .observe(rigged);
}

pub(super) fn beam_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BeamMaterial>>,
) {
    // `whiten`: how far its core is bleached toward white.
    let lit = |colour: LinearRgba, whiten: f32, core: f32, sheath: f32, shape: Vec4| BeamMaterial {
        hot: (colour.to_vec3().lerp(Vec3::ONE, whiten) * core).extend(1.0),
        tint: (colour.to_vec3() * sheath).extend(1.0),
        shape,
    };
    commands.insert_resource(BeamAssets {
        // One metre along +Y, stretched to each beam's length.
        mesh: meshes.add(Cylinder::new(1.0, 1.0).mesh().without_caps()),
        ball: meshes.add(Sphere::new(1.0)),
        bolt: materials.add(lit(SKILL, 0.6, 30.0, 8.0, Vec4::new(3.0, 1.0, 0.35, 0.0))),
        spark: materials.add(lit(SKILL, 0.6, 14.0, 3.0, Vec4::new(4.0, 1.5, 0.0, 1.0))),
        trace: materials.add(lit(POINTER, 0.0, 3.0, 2.0, Vec4::new(2.0, 0.5, 0.0, 0.0))),
    });
}

/// Once the model is in: the nodes the drone moves for itself.
#[allow(clippy::too_many_arguments)]
pub(super) fn rigged(
    ready: On<WorldInstanceReady>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    players: Query<(), With<AnimationPlayer>>,
    transforms: Query<&Transform>,
    painted: Query<(&MeshMaterial3d<StandardMaterial>, &GltfMaterialName)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
    mut drones: Query<&mut Drone>,
) {
    let Ok(parent) = parents.get(ready.entity) else {
        return;
    };
    let Ok(mut drone) = drones.get_mut(parent.parent()) else {
        return;
    };
    let named = |wanted: &str| {
        children
            .iter_descendants(ready.entity)
            .find(|&part| names.get(part).is_ok_and(|n| n.as_str() == wanted))
    };
    let player = children
        .iter_descendants(ready.entity)
        .find(|&part| players.contains(part));
    // Its lights are its own: one material between two drones lit both
    // as the last of them was armed.
    let lit: Vec<Entity> = children
        .iter_descendants(ready.entity)
        .filter(|part| painted.get(*part).is_ok_and(|(_, name)| name.0 == "led"))
        .collect();
    let led = lit
        .first()
        .and_then(|part| painted.get(*part).ok())
        .and_then(|(material, _)| materials.get(&material.0).cloned())
        .map(|own| materials.add(own));
    if let Some(led) = &led {
        for part in &lit {
            commands.entity(*part).insert(MeshMaterial3d(led.clone()));
        }
    }
    match (player, named("arm_00"), named("muzzle"), named("laser")) {
        (Some(player), Some(arm), Some(muzzle), Some(laser)) => {
            drone.rig = Some(Rig {
                player,
                arm,
                arm_rest: transforms.get(arm).map_or(Quat::IDENTITY, |t| t.rotation),
                muzzle,
                laser,
                led,
            });
        }
        found => warn!("drone: {MODEL} lacks its player, arm_00, muzzle or laser: {found:?}"),
    }
}

/// The drone's clips in one graph, once the glb is in.
pub(super) fn clips(
    mut commands: Commands,
    loading: Option<Res<Loading>>,
    gltfs: Res<Assets<Gltf>>,
    animation_clips: Res<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let Some(loading) = loading else {
        return;
    };
    let Some(gltf) = gltfs.get(&loading.0) else {
        return;
    };
    let names = [
        "idle",
        "forward",
        "forward_right",
        "right",
        "backward_right",
        "backward",
        "backward_left",
        "left",
        "forward_left",
        "deploy",
        "deploy_arm",
    ];
    let Some(handles) = names
        .iter()
        .map(|name| gltf.named_animations.get(*name).cloned())
        .collect::<Option<Vec<_>>>()
    else {
        warn!("drone: {MODEL} lacks one of its clips {names:?}");
        commands.remove_resource::<Loading>();
        return;
    };
    let length = |i: usize| {
        animation_clips
            .get(&handles[i])
            .map_or(1.0, |clip| clip.duration())
    };
    let (deploy_length, arm_length) = (length(9), length(10));
    let (graph, nodes) = AnimationGraph::from_clips(handles);
    commands.insert_resource(Clips {
        graph: graphs.add(graph),
        idle: nodes[0],
        leans: std::array::from_fn(|i| nodes[1 + i]),
        deploy: (nodes[9], deploy_length),
        arm: (nodes[10], arm_length),
    });
    commands.remove_resource::<Loading>();
}

pub(super) type Owner<'a> = (&'a Transform, &'a Figure, Has<Aboard>, Option<&'a Fight>);
/// A figure the player has picked, other than the player, an ally, a drone or
/// a store; the player's drone goes for it only with the player's weapon out.
pub(super) type Picked = (
    With<Selected>,
    Without<Player>,
    Without<Ally>,
    Without<Drone>,
    Without<Store>,
);
/// What a shot hurts: a foe.
pub(super) type Marks = (With<Foe>, Without<Drone>);
/// Every figure but the player.
pub(super) type Others = (With<Figure>, Without<Player>);
