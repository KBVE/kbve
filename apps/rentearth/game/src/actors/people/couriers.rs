//! The city's courier drones: Aeris bodies that hover along its streets over
//! everyone's heads, from one spot to another.

use bevy::gltf::Gltf;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use super::citizens::Spots;
use crate::actors::figure::yaw_of;
use crate::world::anchor::{Carried, CarryApp, Rebased};

const MODEL: &str = "drones/aeris/aeris.glb";
const COURIERS: u32 = 5;
/// Metres over the street, metres a second, and seconds hung at a stop.
const OVER: f32 = 3.0;
const PACE: f32 = 3.2;
const HANGS: f32 = 4.0;
/// Metres off which one is drawn, and how fast it comes round.
const SEEN: f32 = 90.0;
const TURNS: f32 = 2.5;

pub(super) struct CouriersPlugin;

impl Plugin for CouriersPlugin {
    fn build(&self, app: &mut App) {
        app.carry::<Courier>()
            .add_systems(Update, (learn, launch, fly).chain());
    }
}

#[derive(Component)]
struct Courier {
    seed: u32,
    goal: Vec2,
    speed: f32,
    hangs: f32,
    /// Its player, once its model is in.
    player: Option<Entity>,
}

impl Carried for Courier {
    fn carry(&mut self, by: &Rebased) {
        self.goal.carry(by);
    }
}

#[derive(Resource)]
struct Sent(Handle<Gltf>);

/// The drone's sequences: hung in the air, going, and its arms unfolded.
#[derive(Resource)]
struct Flies {
    graph: Handle<AnimationGraph>,
    nodes: [AnimationNodeIndex; 3],
    unfolded: f32,
}

fn learn(
    mut commands: Commands,
    sent: Option<Res<Sent>>,
    known: Option<Res<Flies>>,
    gltfs: Res<Assets<Gltf>>,
    clips: Res<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let (Some(sent), None) = (sent, known) else {
        return;
    };
    let Some(gltf) = gltfs.get(&sent.0) else {
        return;
    };
    let named = ["idle", "forward", "deploy"]
        .map(|name| gltf.named_animations.get(name).cloned().unwrap_or_default());
    let unfolded = clips.get(&named[2]).map_or(1.0, |clip| clip.duration());
    let (graph, nodes) = AnimationGraph::from_clips(named);
    commands.insert_resource(Flies {
        graph: graphs.add(graph),
        nodes: [nodes[0], nodes[1], nodes[2]],
        unfolded,
    });
}

/// Each put over the street once it is known.
fn launch(
    mut commands: Commands,
    assets: Res<AssetServer>,
    spots: Res<Spots>,
    player: Query<&Transform, With<super::Player>>,
    flies: Option<Res<Flies>>,
    sent: Option<Res<Sent>>,
    mut done: Local<bool>,
) {
    if *done || !spots.made() {
        return;
    }
    if sent.is_none() {
        let file = crate::assets_dir().join(MODEL);
        match std::fs::metadata(file).is_ok_and(|file| file.len() > 1024) {
            true => commands.insert_resource(Sent(assets.load(MODEL))),
            false => *done = true,
        }
        return;
    }
    let (Some(_), Ok(player)) = (flies, player.single()) else {
        return;
    };
    *done = true;
    info!("couriers: {COURIERS} over the streets");
    for nth in 0..COURIERS {
        let seed = 40_009 + nth * 131;
        let from = player.translation.xz();
        let Some(at) = spots.onward(from, seed) else {
            continue;
        };
        let y = spots.floor(at).unwrap_or(player.translation.y) + OVER;
        let courier = commands
            .spawn((
                Name::new("courier"),
                Courier {
                    seed,
                    goal: at,
                    speed: 0.0,
                    hangs: nth as f32,
                    player: None,
                },
                Transform::from_xyz(at.x, y, at.y),
                Visibility::default(),
            ))
            .id();
        commands
            .spawn((
                WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(MODEL))),
                Transform::default(),
                ChildOf(courier),
            ))
            .observe(rigged);
    }
}

#[allow(clippy::too_many_arguments)]
fn rigged(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    flies: Option<Res<Flies>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    meshes: Query<(), With<Mesh3d>>,
    mut players: Query<&mut AnimationPlayer>,
    mut couriers: Query<&mut Courier>,
) {
    let Some(flies) = flies else {
        return;
    };
    for part in children.iter_descendants(ready.entity) {
        if meshes.contains(part) {
            commands.entity(part).insert((
                NotShadowCaster,
                bevy::camera::visibility::VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: SEEN * 0.8..SEEN,
                    use_aabb: false,
                },
            ));
        }
        let Ok(mut player) = players.get_mut(part) else {
            continue;
        };
        commands
            .entity(part)
            .insert(AnimationGraphHandle(flies.graph.clone()));
        let [idle, going, unfold] = flies.nodes;
        player.play(idle).repeat();
        player.play(going).repeat().set_weight(0.0);
        (player.play(unfold).pause().set_weight(1.0)).seek_to(flies.unfolded);
        if let Ok(of) = parents.get(ready.entity)
            && let Ok(mut courier) = couriers.get_mut(of.parent())
        {
            courier.player = Some(part);
        }
    }
}

fn fly(
    time: Res<Time>,
    spots: Res<Spots>,
    flies: Option<Res<Flies>>,
    mut players: Query<&mut AnimationPlayer>,
    mut couriers: Query<(&mut Courier, &mut Transform)>,
) {
    let (Some(flies), dt) = (flies, time.delta_secs()) else {
        return;
    };
    for (mut courier, mut at) in &mut couriers {
        let to = courier.goal - at.translation.xz();
        let off = to.length();
        let wanted = match (courier.hangs > 0.0, off < 0.3) {
            (true, _) => {
                courier.hangs -= dt;
                0.0
            }
            (false, true) => {
                courier.hangs = HANGS;
                courier.seed = courier.seed.wrapping_add(7);
                if let Some(next) = spots.onward(courier.goal, courier.seed) {
                    courier.goal = next;
                }
                0.0
            }
            (false, false) => PACE.min(off * 1.5),
        };
        courier.speed += (wanted - courier.speed) * (1.0 - (-2.0 * dt).exp());
        let went = (courier.speed * dt).min(off);
        let way = to.normalize_or_zero() * went;
        at.translation += Vec3::new(way.x, 0.0, way.y);
        if let Some(floor) = spots.floor(at.translation.xz()) {
            let bob = (time.elapsed_secs() * 1.4 + courier.seed as f32).sin() * 0.06;
            at.translation.y += (floor + OVER + bob - at.translation.y) * (1.0 - (-2.0 * dt).exp());
        }
        if wanted > 0.0 {
            let turned = Quat::from_rotation_y(yaw_of(to));
            at.rotation = at.rotation.slerp(turned, 1.0 - (-TURNS * dt).exp());
        }
        if let Some(mut player) = courier.player.and_then(|p| players.get_mut(p).ok())
            && let Some(going) = player.animation_mut(flies.nodes[1])
        {
            let share = courier.speed / PACE;
            going.set_weight(share);
            if let Some(idle) = player.animation_mut(flies.nodes[0]) {
                idle.set_weight(1.0 - share);
            }
        }
    }
}
