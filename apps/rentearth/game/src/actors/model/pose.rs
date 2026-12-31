//! Dressing a model, copying the body's pose to the face, and choosing and weighing what it plays.

use crate::actors::figure::{FLOORED, Figure, Force, KNOCKED, Side};
use crate::actors::people::SUBMERGED;
use bevy::gltf::GltfMeshName;
use bevy::mesh::VertexAttributeValues;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::world_serialization::WorldInstanceReady;

use super::*;

/// On a model: the graph its character's sequences are played by.
#[derive(Component)]
pub(super) struct Plays(pub(super) Handle<AnimationGraph>);

/// Once the model is in: its animation player given the clips, and its face
/// skeleton paired, node by node up to the model, with the body's nodes of the
/// same name. The face's skin uses only a few of its joints at a light LOD,
/// and copying those alone left the neck they hang from at rest.
#[allow(clippy::too_many_arguments)]
pub(super) fn dress(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    plays: Query<&Plays>,
    children: Query<&Children>,
    players: Query<(), With<AnimationPlayer>>,
    skins: Query<(&SkinnedMesh, &GltfMeshName)>,
    meshes: Query<&GltfMeshName>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    mut worn: Query<&mut Worn>,
    painted: Query<Painted>,
    targets: Query<&bevy::animation::AnimationTargetId>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut unmipped: ResMut<Unmipped>,
    mut fuller: ResMut<Fuller>,
) {
    let Ok(Plays(graph)) = plays.get(ready.entity) else {
        return;
    };
    // The bones below the waist, all that is not the back's or hung on it,
    // are a group a sequence can leave to the gaits. Known only here, where
    // the skeleton is: the graph was made from the file's sequences alone.
    if let Some(mut graph) = graphs.get_mut(graph).filter(|g| g.mask_groups.is_empty()) {
        for bone in children.iter_descendants(ready.entity) {
            let above = std::iter::once(bone)
                .chain(parents.iter_ancestors(bone))
                .any(|at| names.get(at).is_ok_and(|name| name.as_str() == "spine_01"));
            if let (Ok(target), false) = (targets.get(bone), above) {
                graph.add_target_to_mask_group(*target, BELOW);
            }
        }
    }
    let (mut face, mut body) = (None, None);
    let thinned = children.iter_descendants(ready.entity).any(|part| {
        meshes
            .get(part)
            .is_ok_and(|mesh| Thin::of(&mesh.0) != Thin::Whole)
    });
    for part in children.iter_descendants(ready.entity) {
        if players.contains(part) {
            commands
                .entity(part)
                .insert(AnimationGraphHandle(graph.clone()));
            if let Ok(parent) = parents.get(ready.entity)
                && let Ok(mut worn) = worn.get_mut(parent.parent())
            {
                // A model made anew has a player that plays nothing yet.
                worn.player = Some(part);
                worn.started = false;
            }
        }
        if let Ok((material, name)) = painted.get(part) {
            unmipped.0.push(material.0.clone());
            if let Ok(parent) = parents.get(ready.entity) {
                commands.entity(part).insert(PartOf {
                    figure: parent.parent(),
                    hair: name.0.starts_with("hair_"),
                    thin: meshes
                        .get(part)
                        .map_or(Thin::Whole, |mesh| Thin::of(&mesh.0)),
                    thinned,
                });
            }
        }
        // Hair cards: a strand's coverage in the alpha, cut out so cards sort
        // as solids, seen from either side, and shade the face strand by
        // strand: the shadow pass tests a cut-out's alpha.
        if let Ok((material, name)) = painted.get(part)
            && name.0.starts_with("hair_")
            && let Some(mut hair) = standard.get_mut(&material.0)
            && !matches!(hair.alpha_mode, AlphaMode::Mask(_))
        {
            hair.alpha_mode = AlphaMode::Mask(Thin::Whole.cut());
            hair.double_sided = true;
            hair.cull_mode = None;
        }
        if let Ok((material, name)) = painted.get(part)
            && name.0.starts_with("hair_")
            && let Ok(thin) = meshes.get(part).map(|mesh| Thin::of(&mesh.0))
            && thin != Thin::Whole
        {
            let cut = match fuller.0.get(&(material.0.id(), thin)) {
                Some(cut) => Some(cut.clone()),
                None => standard.get(&material.0).cloned().map(|mut hair| {
                    hair.alpha_mode = AlphaMode::Mask(thin.cut());
                    let cut = standard.add(hair);
                    fuller.0.insert((material.0.id(), thin), cut.clone());
                    cut
                }),
            };
            if let Some(cut) = cut {
                commands.entity(part).insert(MeshMaterial3d(cut));
            }
        }
        if let Ok((skin, mesh)) = skins.get(part) {
            match mesh.0 == "Face" {
                true => face = Some(skin),
                false => body = Some(skin),
            }
        }
    }
    // A skeleton is its joints and every node between them and the model.
    let skeleton = |skin: &SkinnedMesh| {
        let mut nodes = std::collections::HashSet::new();
        for &joint in &skin.joints {
            let mut at = joint;
            while at != ready.entity && nodes.insert(at) {
                let Ok(parent) = parents.get(at) else {
                    break;
                };
                at = parent.parent();
            }
        }
        nodes
    };
    let name = |e: &Entity| names.get(*e).map(|n| n.as_str().to_owned()).ok();
    // An outfit hangs on bones the body's own skin leaves alone, twists and
    // fingers' ends: every node under the body's skeleton, not its joints.
    let all: std::collections::HashMap<String, Entity> = body
        .map(|skin| {
            let within = skeleton(skin);
            within
                .iter()
                .filter(|node| {
                    parents
                        .get(**node)
                        .is_ok_and(|of| !within.contains(&of.parent()))
                })
                .flat_map(|top| std::iter::once(*top).chain(children.iter_descendants(*top)))
                .filter_map(|j| Some((name(&j)?, j)))
                .collect()
        })
        .unwrap_or_default();
    commands.entity(ready.entity).insert(Joints(all));
    let (Some(face), Some(body)) = (face, body) else {
        commands.entity(ready.entity).insert(Pairs::default());
        return;
    };
    let body: std::collections::HashMap<String, Entity> = skeleton(body)
        .into_iter()
        .filter_map(|j| Some((name(&j)?, j)))
        .collect();
    let pairs = skeleton(face)
        .into_iter()
        .filter_map(|j| Some((*body.get(&name(&j)?)?, j)))
        .filter(|(from, to)| from != to)
        .collect();
    commands.entity(ready.entity).insert(Pairs(pairs));
}

pub(super) fn copy_pose(models: Query<&Pairs>, mut joints: Query<&mut Transform>) {
    for Pairs(pairs) in &models {
        for &(from, to) in pairs {
            let Ok(pose) = joints.get(from).copied() else {
                continue;
            };
            if let Ok(mut joint) = joints.get_mut(to)
                && *joint != pose
            {
                *joint = pose;
            }
        }
    }
}

/// Turned the way its figure faces, its idle, walk and jog weighted by how
/// fast it goes, the moving ones held to its stride so its feet keep to the
/// ground at any speed between.
/// Metres from the eye past which a figure is not posed, and the margin it
/// comes back within.
pub(super) const POSED_WITHIN: f32 = 160.0;
pub(super) const POSED_MARGIN: f32 = 20.0;
/// How many are given their graph back in one frame: bevy readies every
/// bone of each the frame it is, and a crowd come into reach at once was
/// one long frame.
pub(super) const WOKEN_AT_ONCE: usize = 2;

/// A figure far from the eye has no graph to play: bevy poses every bone
/// of a player that has one, paused or not.
pub(super) fn rest(
    mut commands: Commands,
    models: Res<Models>,
    eye: Query<&GlobalTransform, With<crate::actors::camera::Eye>>,
    mut figures: Query<(&GlobalTransform, &mut Worn)>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let mut woken = 0;
    for (at, mut worn) in &mut figures {
        let Some(player) = worn.player else {
            continue;
        };
        let away = at.translation().distance(eye.translation());
        let far = away
            > match worn.asleep {
                true => POSED_WITHIN - POSED_MARGIN,
                false => POSED_WITHIN,
            };
        if far == worn.asleep {
            continue;
        }
        match (far, models.0.get(&worn.cast)) {
            (true, _) => {
                commands.entity(player).remove::<AnimationGraphHandle>();
            }
            (false, Some(_)) if woken >= WOKEN_AT_ONCE => continue,
            (false, Some(model)) => {
                woken += 1;
                commands
                    .entity(player)
                    .insert(AnimationGraphHandle(model.graph.clone()));
            }
            (false, None) => continue,
        }
        worn.asleep = far;
    }
}

/// A figure as `animate` poses it.
pub(super) type Posed = (
    &'static Figure,
    &'static mut Worn,
    Option<&'static Weapon>,
    Option<&'static Exhibit>,
    Has<OwnClock>,
    Option<&'static Carriage>,
);

pub(super) fn animate(
    time: Res<Time>,
    models: Res<Models>,
    real: Res<Time<Real>>,
    mut figures: Query<Posed>,
    mut roots: Query<&mut Transform>,
    mut afloat: Query<&mut Afloat>,
    mut players: Query<&mut AnimationPlayer>,
) {
    for (figure, mut worn, weapon, exhibit, own_clock, carriage) in &mut figures {
        let tick = match own_clock {
            true => real.delta_secs(),
            false => time.delta_secs(),
        };
        if worn.asleep {
            continue;
        }
        let Some(model) = models.0.get(&worn.cast) else {
            continue;
        };
        // Getting up, the body is turned as the fall left it lying, by as
        // much as the getting up has taken over from the death.
        let stirred = figure.getting_up.map_or(0.0, |into| ease(into / STIRS));
        // Down by a pair's sequence, it comes down onto the ground as its
        // getting up lies there, turned so from the first.
        let lands = worn
            .fell
            .filter(|_| worn.thrown)
            .and_then(|fell| model.grips.get(fell))
            .map_or(0.0, |grip| grip.lands);
        let landed = match (worn.thrown, figure.fallen, figure.getting_up) {
            (true, Some(into), _) => ease((into - lands) / LANDS_IN),
            (true, None, Some(_)) => 1.0,
            _ => 0.0,
        };
        let turned = if worn.thrown { landed } else { stirred };
        worn.letting_go = worn
            .letting_go
            .map(|(getup, at, weight, since)| (getup, at, weight, since + tick))
            .filter(|(.., since)| *since < CUT_SHORT);
        if let Ok(mut root) = roots.get_mut(worn.model) {
            let rotation = Quat::from_rotation_y(figure.yaw + FACING + worn.turned_up * turned);
            let carried = match (figure.fallen, worn.fell.and_then(|death| model.part(death))) {
                (Some(into), Some(death)) => rotation * (root.scale * death.cycle.drifted(into)),
                _ => Vec3::ZERO,
            };
            let translation = root.translation.with_x(carried.x).with_z(carried.z);
            if root.rotation != rotation || root.translation != translation {
                (root.rotation, root.translation) = (rotation, translation);
            }
        }
        let Some(player) = worn.player else {
            continue;
        };
        let Ok(mut player) = players.get_mut(player) else {
            continue;
        };
        // Every sequence is held and seeked by hand, wrapped at its cycle:
        // played by its own clock, each ran on through frames Unreal holds at
        // its end and seemed to stall before starting again.
        if !worn.started {
            for node in [model.idle, model.walk.node]
                .into_iter()
                .chain(model.jog.map(|j| j.node))
                .chain(
                    [model.jump, model.fall, model.land]
                        .into_iter()
                        .chain(model.climbs)
                        .chain([model.swim, model.tread])
                        .chain(model.relaxed.into_iter().flatten().map(Some))
                        .chain(model.breaks.iter().flatten().copied().map(Some))
                        .chain(model.acts.values().copied().map(Some))
                        .chain(model.above.values().copied().map(Some))
                        .chain(
                            (model.bare.crouch.into_iter().flatten())
                                .chain(model.bare.sprint)
                                .map(Some),
                        )
                        .flatten()
                        .map(|p| p.node),
                )
            {
                player.play(node).repeat().pause().set_weight(0.0);
            }
            worn.started = true;
        }
        // A weapon's sequences are those of how it is held; with none, of
        // how the last was, while the arms let go of it. Another drill's
        // are started when first it is held so, and the last one's let go.
        let firearm = weapon.map_or(worn.firearm, |weapon| weapon.firearm);
        if firearm != worn.firearm {
            for node in model.arms[worn.firearm as usize].nodes() {
                if let Some(active) = player.animation_mut(node) {
                    active.set_weight(0.0);
                }
            }
            (worn.firearm, worn.drilled) = (firearm, false);
        }
        let drill = &model.arms[firearm as usize];
        if !worn.drilled {
            for node in drill.nodes() {
                if !player.is_playing_animation(node) {
                    player.play(node).repeat().pause().set_weight(0.0);
                }
            }
            worn.drilled = true;
        }
        // In the museum one sequence is played alone, where it is held.
        if let Some(exhibit) = exhibit {
            worn.exhibited = true;
            for part in (model.every.values())
                .chain(model.above.values())
                .chain(model.arms.iter().flat_map(|drill| &drill.above))
            {
                if let Some(active) = player.animation_mut(part.node) {
                    active.set_weight(0.0);
                }
            }
            let Some(shown) = model.every.get(&exhibit.sequence) else {
                continue;
            };
            if !player.is_playing_animation(shown.node) {
                player.play(shown.node).repeat().pause();
            }
            let fading = exhibit.from.as_ref().and_then(|(name, at, weight)| {
                Some((model.every.get(name)?, *at, weight.clamp(0.0, 1.0)))
            });
            let leaving = fading.map_or(0.0, |(.., weight)| weight);
            if let Some((before, at, weight)) = fading {
                if !player.is_playing_animation(before.node) {
                    player.play(before.node).repeat().pause();
                }
                if let Some(active) = player.animation_mut(before.node) {
                    active
                        .set_weight(weight)
                        .seek_to(before.cycle.start + at.clamp(0.0, before.cycle.length));
                }
            }
            if let Some(active) = player.animation_mut(shown.node) {
                active
                    .set_weight(1.0 - leaving)
                    .seek_to(shown.cycle.start + exhibit.at.clamp(0.0, shown.cycle.length));
            }
            if let Ok(mut root) = roots.get_mut(worn.model) {
                let carried = match exhibit.carried {
                    true => root.rotation * (root.scale * shown.cycle.drifted(exhibit.at)),
                    false => Vec3::ZERO,
                };
                root.translation.x = carried.x;
                root.translation.z = carried.z;
            }
            continue;
        }
        // Out of the museum's hands, every sequence is let go: play sets
        // some only now and then, and one left held there blends with all.
        if std::mem::take(&mut worn.exhibited) {
            for part in (model.every.values())
                .chain(model.above.values())
                .chain(model.arms.iter().flat_map(|drill| &drill.above))
            {
                if let Some(active) = player.animation_mut(part.node) {
                    active.set_weight(0.0);
                }
            }
        }
        // One of the crowd stands and goes at its ease, by its own
        // sequences where the model has them.
        let as_gait = |part: Part| Gait {
            node: part.node,
            start: part.cycle.start,
            length: part.cycle.length,
            speed: part.cycle.speed,
        };
        let (idle_node, idle_cycle, walk_gait, jog_gait) = match (figure.relaxed, model.relaxed) {
            (true, Some([idle, walk, jog])) => {
                (idle.node, idle.cycle, as_gait(walk), Some(as_gait(jog)))
            }
            _ => (model.idle, model.idle_cycle, model.walk, model.jog),
        };
        // A carriage's sequences are set playing when it is first had, and
        // what they take over from let go.
        let carried = carriage.and_then(|carriage| model.carried.get(&carriage.0));
        let had = carriage.filter(|_| carried.is_some()).map(|c| c.0.as_str());
        if worn.carriage.as_deref() != had {
            let before = worn.carriage.take();
            let before = before.and_then(|name| model.carried.get(&name));
            for node in [model.idle, model.walk.node]
                .into_iter()
                .chain(model.jog.map(|jog| jog.node))
                .chain(
                    (model.relaxed.into_iter().flatten())
                        .chain(model.bare.sprint)
                        .chain(model.breaks[WITH_PURPOSE].iter().copied())
                        .chain(model.breaks[AT_EASE].iter().copied())
                        .map(|part| part.node),
                )
                .chain(before.into_iter().flat_map(Borne::nodes))
            {
                if let Some(active) = player.animation_mut(node) {
                    active.set_weight(0.0);
                }
            }
            for node in carried.into_iter().flat_map(Borne::nodes) {
                if !player.is_playing_animation(node) {
                    player.play(node).repeat().pause().set_weight(0.0);
                }
            }
            worn.carriage = had.map(str::to_owned);
            worn.fidget = None;
        }
        let (idle_node, idle_cycle) = (carried.and_then(|carried| carried.idle))
            .map_or((idle_node, idle_cycle), |idle| (idle.node, idle.cycle));
        let walk_gait = carried.and_then(|c| c.walk).unwrap_or(walk_gait);
        let jog_gait = carried.and_then(|c| c.jog).or(jog_gait);
        worn.resting = (worn.resting + tick) % idle_cycle.length.max(0.01);
        let wanted = (figure.speed / START).clamp(0.0, 1.0);
        worn.moving = settled(worn.moving, wanted, tick);
        let (idle, walk, jog, reach) = gaits(walk_gait, jog_gait, figure.speed, worn.moving);
        worn.stride = (worn.stride + tick * figure.speed / reach.max(0.01)).fract();
        let air = in_the_air(
            figure.aloft,
            figure.landed.map(|since| (since, figure.flew)),
            model.jump.map_or(0.0, |p| p.cycle.length),
            model.fall.is_some(),
            model.land.is_some(),
            // Only a light landing is walked out of.
            match figure.landing {
                crate::actors::figure::Landing::Light => worn.moving,
                _ => 0.0,
            },
            figure.landing.seconds(),
        );
        let climb = figure.climb.map(|climb| {
            let (weight, through) = climbing(climb.since, climb.reach.seconds());
            (climb.reach as usize, weight, through)
        });
        let mut climbed = 0.0;
        for (i, part) in model.climbs.iter().enumerate() {
            let Some(part) = part else { continue };
            let Some(active) = player.animation_mut(part.node) else {
                continue;
            };
            let (weight, through) = match climb {
                Some((reach, weight, through)) if reach == i => (weight, through),
                _ => (0.0, 0.0),
            };
            climbed += weight;
            // One longer than its climb is played at its own pace from its
            // start, the mantle past where it is stood; one shorter is
            // spread over the climb.
            let seconds = figure.climb.map_or(0.0, |climb| climb.reach.seconds());
            let into = match part.cycle.length > seconds {
                true => through * seconds,
                false => through * part.cycle.length,
            };
            active.set_weight(weight).seek_to(part.cycle.start + into);
        }
        let dt = tick;
        let wanted = if figure.swimming { 1.0 } else { 0.0 };
        worn.wet = settled(worn.wet, wanted, dt);
        let (swim, tread) = match (model.swim, model.tread) {
            (Some(swim), Some(tread)) => {
                worn.stroke = (worn.stroke
                    + dt * (figure.speed / SWIM_PACE).max(0.4) / swim.cycle.length.max(0.01))
                .fract();
                worn.treading = (worn.treading + dt) % tread.cycle.length.max(0.01);
                let (swimming, treading) = swum(worn.wet, worn.moving);
                if let Ok(mut afloat) = afloat.get_mut(worn.model) {
                    afloat.0 = floated(swimming, treading);
                }
                for (part, weight, into) in [
                    (swim, swimming, worn.stroke * swim.cycle.length),
                    (tread, treading, worn.treading),
                ] {
                    if let Some(active) = player.animation_mut(part.node) {
                        active.set_weight(weight).seek_to(part.cycle.start + into);
                    }
                }
                (swimming, treading)
            }
            _ => (0.0, 0.0),
        };
        let free = (1.0 - air.jump.0 - air.fall.0 - air.land.0 - climbed - swim - tread).max(0.0);
        // What is played once over the standing and the going, each taking
        // what the one before it left: sat on a bench, sliding, going down
        // onto the haunches or up, and the feet stepping round. And first
        // a roll over the ground, which is the rolled landing from where it
        // touches.
        let up_in_arms = weapon.is_some_and(|weapon| weapon.up());
        worn.drew = match up_in_arms && !worn.up {
            true => 0.0,
            false => worn.drew + tick,
        };
        worn.up = up_in_arms;
        let act = |name: &str| {
            up_in_arms
                .then(|| drill.acts.get(name))
                .flatten()
                .or(model.acts.get(name))
                .copied()
        };
        let down = figure.aloft.is_none() && figure.climb.is_none() && !figure.swimming;
        worn.slid = settled(
            worn.slid,
            if figure.sliding.is_some() { 1.0 } else { 0.0 },
            dt,
        );
        worn.sighted = settled(
            worn.sighted,
            if figure.aiming && up_in_arms {
                1.0
            } else {
                0.0
            },
            dt,
        );
        let sat = if figure.seated { 1.0 } else { 0.0 };
        worn.seat += (sat - worn.seat).clamp(-dt / SITS_IN, dt / SITS_IN);
        if figure.crouched != worn.was_low {
            worn.was_low = figure.crouched;
            // Out of a slide it is down already.
            worn.shift = (worn.slid < 0.2).then_some((figure.crouched, 0.0));
        }
        worn.shift = worn
            .shift
            .map(|(lower, into)| (lower, into + dt))
            .filter(|(_, into)| *into < SHIFTS_IN && down && figure.speed < 0.5);
        let turning = match worn.faced.is_nan() {
            true => 0.0,
            false => {
                use std::f32::consts::{PI, TAU};
                ((figure.yaw - worn.faced + PI).rem_euclid(TAU) - PI) / dt.max(1e-4)
            }
        };
        worn.faced = figure.yaw;
        let stood = down
            && figure.speed < 0.3
            && !figure.crouched
            && !figure.seated
            && figure.landed.is_none()
            && figure.sliding.is_none()
            && figure.rolling.is_none();
        worn.turn = match worn.turn {
            Some((left, into)) if into + dt < SHUFFLE && stood => Some((left, into + dt)),
            None if stood && turning.abs() > TURNS_AT => Some((turning > 0.0, 0.0)),
            _ => None,
        };
        for node in worn.loose.drain(..) {
            if let Some(active) = player.animation_mut(node) {
                active.set_weight(0.0);
            }
        }
        for part in model.acts.values() {
            if let Some(active) = player.animation_mut(part.node) {
                active.set_weight(0.0);
            }
        }
        for part in (model.above.values())
            .chain(&drill.above)
            .chain(model.reels())
        {
            if let Some(active) = player.animation_mut(part.node) {
                active.set_weight(0.0);
            }
        }
        let stunned = match (figure.stunned, model.stun) {
            (Some((into, lasts)), Some(stun)) => {
                let over = ease(into / 0.15) * ease((lasts - into) / 0.25);
                let [held, end] = reeling(into, lasts, stun.map(|part| part.cycle.length));
                // The end first, and the hold what of the stun it leaves.
                let rest = 1.0 - over * end.1;
                [
                    (Some(stun[end.0]), over * end.1, end.2),
                    (Some(stun[held.0]), over * held.1 / rest.max(1e-3), held.2),
                ]
            }
            _ => [(None, 0.0, 0.0); 2],
        };
        let turns = carried.map_or([None; 2], |carried| carried.turns);
        for part in turns.into_iter().flatten() {
            if let Some(active) = player.animation_mut(part.node) {
                active.set_weight(0.0);
            }
        }
        // The rifle's are among the model's.
        if firearm != Firearm::Rifle {
            for part in drill.acts.values() {
                if let Some(active) = player.animation_mut(part.node) {
                    active.set_weight(0.0);
                }
            }
        }
        // Going, the arms' own are played from the waist up over the gait,
        // by how far it is going: each with its weight there and seconds in.
        let mut over: Vec<(Part, f32, f32)> = Vec::new();
        let settled_in = ease((worn.seat - 0.85) / 0.15);
        let mut left = 1.0;
        // Each with whether a weapon's own sequence, which says where the
        // left hand is.
        let mut acted: Vec<(Part, f32, f32)> = Vec::new();
        // What there is only a weapon's own sequence of, bare hands or not.
        let armed_or_not = |name: &str| drill.acts.get(name).copied();
        let held_to = if worn.thrown { lands } else { f32::MAX };
        for (part, weight, into) in [
            // One of a pair that stays on its feet.
            match figure
                .gripped
                .and_then(|(name, into)| Some((model.part(name)?, into)))
            {
                Some((grip, into)) => (
                    Some(grip),
                    ease(into / GRIPS) * ease((grip.cycle.length - into) / LETS_GO),
                    into,
                ),
                None => (None, 0.0, 0.0),
            },
            match (figure.fallen, worn.rose.and_then(|getup| model.part(getup))) {
                (Some(_), Some(getup)) if landed > 0.0 => {
                    (Some(getup), landed, getup.cycle.rising().0)
                }
                _ => (None, 0.0, 0.0),
            },
            match (figure.fallen, worn.fell.and_then(|death| model.part(death))) {
                (Some(into), Some(death)) => (
                    Some(death),
                    ease(into / 0.15),
                    into.min(held_to).min(death.cycle.length - 0.05),
                ),
                (None, Some(death)) if figure.getting_up.is_some() && !worn.thrown => {
                    (Some(death), 1.0 - stirred, death.cycle.length - 0.05)
                }
                _ => (None, 0.0, 0.0),
            },
            match worn.letting_go.and_then(|(getup, at, weight, since)| {
                Some((model.part(getup)?, at, weight, since))
            }) {
                Some((getup, at, weight, since)) => {
                    (Some(getup), weight * (1.0 - ease(since / CUT_SHORT)), at)
                }
                None => (None, 0.0, 0.0),
            },
            match (
                figure.getting_up,
                worn.rose.and_then(|getup| model.part(getup)),
            ) {
                (Some(into), Some(getup)) => {
                    let (from, stood) = getup.cycle.rising();
                    (
                        Some(getup),
                        match worn.thrown {
                            true => ease((stood - into) / 0.4),
                            false => stirred * ease((stood - into) / 0.4),
                        },
                        from + into,
                    )
                }
                _ => (None, 0.0, 0.0),
            },
            match (figure.knocked, knock_taken(model, figure)) {
                (Some(into), Some(knock)) => (
                    Some(knock),
                    ease(into / 0.1) * ease((KNOCKED - into) / 0.3),
                    into % knock.cycle.length.max(0.01),
                ),
                _ => (None, 0.0, 0.0),
            },
            stunned[0],
            stunned[1],
            match hit_taken(model, figure) {
                Some(hit) if figure.struck < hit.cycle.length => (
                    Some(hit),
                    ease(figure.struck / 0.08) * ease((hit.cycle.length - figure.struck) / 0.3),
                    figure.struck,
                ),
                _ => (None, 0.0, 0.0),
            },
            // A shot is the body's only where it stands: going, the legs
            // are the gait's.
            match armed_or_not("fire") {
                Some(shot) if up_in_arms && figure.fired < shot.cycle.length => (
                    Some(shot),
                    ease(figure.fired / 0.03) * ease((shot.cycle.length - figure.fired) / 0.3),
                    figure.fired,
                ),
                _ => (None, 0.0, 0.0),
            },
            // A strike with the weapon, the arms' and the back's.
            match armed_or_not("melee") {
                Some(bash) if up_in_arms && figure.bashed < bash.cycle.length => (
                    Some(bash),
                    ease(figure.bashed / 0.06) * ease((bash.cycle.length - figure.bashed) / 0.25),
                    figure.bashed,
                ),
                _ => (None, 0.0, 0.0),
            },
            // A grenade tossed: the left hand's, the weapon kept in the
            // right.
            match armed_or_not("toss") {
                Some(toss) if figure.tossed < toss.cycle.length => (
                    Some(toss),
                    ease(figure.tossed / 0.08) * ease((toss.cycle.length - figure.tossed) / 0.25),
                    figure.tossed,
                ),
                _ => (None, 0.0, 0.0),
            },
            // Where it stands, as the shot is: changing the magazine, and
            // the trigger pulled on none.
            match (figure.reloading, armed_or_not("reload")) {
                (Some(into), Some(reload)) if up_in_arms => (
                    Some(reload),
                    ease(into / 0.15) * ease((reload.cycle.length - into) / 0.25),
                    into,
                ),
                _ => (None, 0.0, 0.0),
            },
            match armed_or_not("dryfire") {
                Some(click) if up_in_arms && figure.clicked < click.cycle.length => (
                    Some(click),
                    ease(figure.clicked / 0.05)
                        * ease((click.cycle.length - figure.clicked) / 0.25),
                    figure.clicked,
                ),
                _ => (None, 0.0, 0.0),
            },
            match figure.rolling {
                Some(into) => (
                    act(figure.dodge.named()),
                    ease(into / 0.1) * ease((crate::actors::figure::ROLL - into) / 0.25),
                    into,
                ),
                None => (None, 0.0, 0.0),
            },
            (
                act("sit"),
                settled_in,
                act("sit").map_or(0.0, |sit| worn.resting % sit.cycle.length.max(0.01)),
            ),
            (
                act("sit_up"),
                (1.0 - settled_in) * ease(worn.seat / 0.1),
                RISES.0 + (1.0 - worn.seat) * (RISES.1 - RISES.0),
            ),
            (
                act("slide"),
                worn.slid,
                act("slide").map_or(0.0, |slide| worn.resting % slide.cycle.length.max(0.01)),
            ),
            match worn.shift {
                Some((lower, into)) => (
                    act(if lower { "crouch_down" } else { "crouch_up" }),
                    ease(into / 0.1) * ease((SHIFTS_IN - into) / 0.3),
                    into,
                ),
                None => (None, 0.0, 0.0),
            },
            match worn.turn {
                Some((to_left, into)) => (
                    turns[usize::from(!to_left)]
                        .filter(|_| !up_in_arms)
                        .or_else(|| act(if to_left { "turn_l" } else { "turn_r" })),
                    ease(into / 0.12) * ease((SHUFFLE - into) / 0.2),
                    into,
                ),
                None => (None, 0.0, 0.0),
            },
            // The weapon brought up, under whatever else the arms are about.
            match armed_or_not(DRAWN) {
                Some(equip) if up_in_arms && worn.drew < equip.cycle.length => (
                    Some(equip),
                    ease(worn.drew / 0.1) * ease((equip.cycle.length - worn.drew) / 0.3),
                    worn.drew,
                ),
                _ => (None, 0.0, 0.0),
            },
            // Sighting where it stands, the weapon is at the shoulder and
            // the eye; going, it is carried as the gaits carry it.
            (
                armed_or_not("aim"),
                worn.sighted,
                armed_or_not("aim").map_or(0.0, |aim| worn.resting % aim.cycle.length.max(0.01)),
            ),
        ] {
            let Some(part) = part else { continue };
            // Where it stands the whole body's is played, taking its share;
            // going, the one for the body above the waist, taking none.
            let apart = model.apart.get(&part.node).copied();
            let (weight, going) = match apart {
                Some(_) => (weight * (1.0 - worn.moving), weight * worn.moving * left),
                None => (weight, 0.0),
            };
            if let Some(above) = apart.filter(|_| going > 0.0) {
                if let Some(active) = player.animation_mut(above.node) {
                    active
                        .set_weight(going * free * OVER)
                        .seek_to(above.cycle.start + into.min(above.cycle.length));
                }
                over.push((above, going * free, into));
            }
            let weight = weight * left;
            left -= weight;
            if weight <= 0.0 {
                continue;
            }
            // A pack's are not held ready on every figure: one is taken up
            // when it is first played.
            if !player.is_playing_animation(part.node) {
                player.play(part.node).repeat().pause();
            }
            worn.loose.push(part.node);
            if let Some(active) = player.animation_mut(part.node) {
                active
                    .set_weight(weight * free)
                    .seek_to(part.cycle.start + into.min(part.cycle.length));
            }
            acted.push((part, weight * free, into));
        }
        // The weapon is brought onto its aim only while the arms are not
        // about something else: changing a magazine, a roll, a fall.
        let aim_node = armed_or_not("aim").map(|aim| aim.node);
        let aimed: f32 = acted
            .iter()
            .filter(|(part, _, _)| Some(part.node) == aim_node)
            .map(|(_, weight, _)| *weight)
            .sum();
        // Nor while they are about something else over the gait.
        let aim_above = aim_node
            .and_then(|aim| model.apart.get(&aim))
            .map(|aim| aim.node);
        let others: f32 = over
            .iter()
            .filter(|(part, _, _)| Some(part.node) != aim_above)
            .map(|(_, weight, _)| *weight)
            .sum();
        let busy = ((1.0 - left) * free - aimed).max(0.0) + (1.0 - free) + others;
        worn.steady = worn.sighted * (1.0 - busy).clamp(0.0, 1.0);
        let ground = free * left;
        let (idle, walk, jog) = (idle * ground, walk * ground, jog * ground);
        // Standing long enough it takes a break, one of its kind played once
        // over the standing and given back to it: shifting its weight,
        // looking about, and among the crowd a nod or a beckoning.
        let kind = match (up_in_arms, figure.crouched, figure.relaxed) {
            (true, _, _) => UNDER_ARMS,
            (false, true, _) => ON_ITS_HAUNCHES,
            (false, false, true) => AT_EASE,
            (false, false, false) => WITH_PURPOSE,
        };
        let still = figure.speed < 0.05
            && figure.aloft.is_none()
            && figure.landed.is_none()
            && figure.climb.is_none()
            && !figure.swimming
            // None was made for a weapon held low.
            && !(figure.crouched && up_in_arms)
            && left > 0.99
            && !figure.aiming;
        let step = tick;
        let mut taken = 0.0;
        let breaks = |of: usize| match (of, carried) {
            (UNDER_ARMS, _) => &drill.breaks,
            (WITH_PURPOSE | AT_EASE, Some(carried)) if !carried.breaks.is_empty() => {
                &carried.breaks
            }
            _ => &model.breaks[of],
        };
        match (still, worn.fidget) {
            (true, Some((of, which, into))) => match breaks(of).get(which) {
                Some(part) if into < part.cycle.length && of == kind => {
                    let over =
                        ease(into / INTO_A_BREAK) * ease((part.cycle.length - into) / INTO_A_BREAK);
                    if let Some(active) = player.animation_mut(part.node) {
                        active
                            .set_weight(idle * over)
                            .seek_to(part.cycle.start + into);
                    }
                    taken = over;
                    worn.fidget = Some((of, which, into + step));
                }
                done => {
                    if let Some(active) = done.and_then(|part| player.animation_mut(part.node)) {
                        active.set_weight(0.0);
                    }
                    worn.fidget = None;
                }
            },
            (true, None) => {
                worn.calm -= step;
                if worn.calm <= 0.0 && !breaks(kind).is_empty() {
                    let chance = ((time.elapsed_secs() * 12.9898).sin() * 43_758.547)
                        .fract()
                        .abs();
                    let which = (chance * breaks(kind).len() as f32) as usize;
                    worn.fidget = Some((kind, which.min(breaks(kind).len() - 1), 0.0));
                    worn.calm = BEFORE_A_BREAK.0 + chance * (BEFORE_A_BREAK.1 - BEFORE_A_BREAK.0);
                }
            }
            (false, Some((of, which, _))) => {
                if let Some(active) = breaks(of)
                    .get(which)
                    .and_then(|part| player.animation_mut(part.node))
                {
                    active.set_weight(0.0);
                }
                worn.fidget = None;
            }
            (false, None) => {}
        }
        let idle = idle * (1.0 - taken);
        // A weapon in the hands takes the idle, the gaits and the air over,
        // weight for weight; its sequences stride at their own lengths.
        let holding = weapon.is_some_and(|weapon| weapon.up()) && drill.gaits.is_some();
        worn.armed = settled(worn.armed, if holding { 1.0 } else { 0.0 }, tick);
        // What the sequences holding a weapon say of the left hand, each by
        // how much of the pose it is.
        let (mut on, mut of) = (0.0, 0.0);
        let mut turned = 0.0;
        // Over the gaits it says so as many times over as it is weighed.
        for (part, weight, into) in &over {
            on += weight * OVER * part.cycle.supported(*into);
            turned += weight * OVER * part.cycle.swung;
            of += weight * OVER;
        }
        // A sequence made for a weapon says where the left hand is on it.
        for (part, weight, into) in &acted {
            if model
                .acts
                .iter()
                .any(|(name, with)| name.starts_with("rifle_") && with.node == part.node)
                || drill.acts.values().any(|with| with.node == part.node)
            {
                on += weight * part.cycle.supported(*into);
                turned += weight * part.cycle.swung;
                of += weight;
            }
        }
        // A harder landing is its own sequence, with a weapon and without.
        let hard = figure.landing.named();
        // Only while it lands: the rolled one is also the roll over the
        // ground, and set to nothing here each frame after a landing of
        // that kind, a roll was a figure gliding upright.
        let landing = |with: bool| {
            figure.landed?;
            let name = hard?;
            match with {
                true => drill.acts.get(name).copied(),
                false => model.acts.get(name).copied(),
            }
        };
        if hard.is_some() {
            for part in [model.land, drill.air[2]].into_iter().flatten() {
                if let Some(active) = player.animation_mut(part.node) {
                    active.set_weight(0.0);
                }
            }
        }
        for (n, (part, (weight, into))) in [
            (model.jump, air.jump),
            (model.fall, air.fall),
            (landing(false).or(model.land), air.land),
        ]
        .into_iter()
        .enumerate()
        {
            let falling = n == 1;
            let within = |part: Part| match falling {
                true => into % part.cycle.length.max(0.01),
                false => into.min(part.cycle.length.max(0.01)),
            };
            let with = match n {
                2 => landing(true).or(drill.air[2]),
                _ => drill.air[n],
            };
            let bare = match with {
                Some(_) => weight * (1.0 - worn.armed),
                None => weight,
            };
            if let Some(part) = part
                && let Some(active) = player.animation_mut(part.node)
            {
                active
                    .set_weight(bare)
                    .seek_to(part.cycle.start + within(part));
            }
            if let Some(part) = with
                && let Some(active) = player.animation_mut(part.node)
            {
                let held = weight * worn.armed;
                active
                    .set_weight(held)
                    .seek_to(part.cycle.start + within(part));
                on += held * part.cycle.supported(within(part));
                turned += held * part.cycle.swung;
                of += held;
            }
        }
        // A crouch takes the idle and the gaits over from below, and a
        // sprint the jog from above, in whichever set has them.
        let dt = tick;
        worn.low = settled(worn.low, if figure.crouched { 1.0 } else { 0.0 }, dt);
        let fast = jog_gait.map_or(0.0, |jog| {
            ((figure.speed - jog.speed) / (SPRINTS_AT - jog.speed)).clamp(0.0, 1.0)
        });
        let going = walk + jog;
        let armed = worn.armed;
        let shares = spread(-figure.bearing);
        let mut lowered =
            |set: Stances, others: [Option<Part>; 7], share: f32, supports: bool| -> (f32, f32) {
                let low = if set.crouch.is_some() { worn.low } else { 0.0 };
                let dashing = if set.sprint.is_some() { fast } else { 0.0 };
                if let Some([still, moving]) = set.crouch {
                    let covered = (moving.cycle.speed * moving.cycle.length).max(0.01);
                    worn.creep = (worn.creep + dt * figure.speed / covered * share).fract();
                    let mut plays = fanned(moving, others, going * low * share, worn.creep, shares);
                    plays.push((
                        still,
                        idle * low * share,
                        worn.resting % still.cycle.length.max(0.01),
                    ));
                    for (part, weight, into) in plays {
                        if let Some(active) = player.animation_mut(part.node) {
                            active.set_weight(weight).seek_to(part.cycle.start + into);
                            if supports {
                                on += weight * part.cycle.supported(into);
                                turned += weight * part.cycle.swung;
                                of += weight;
                            }
                        }
                    }
                }
                if let Some(part) = set.sprint {
                    let covered = (part.cycle.speed * part.cycle.length).max(0.01);
                    worn.dash = (worn.dash + dt * figure.speed / covered * share).fract();
                    let weight = jog * dashing * (1.0 - low) * share;
                    let into = worn.dash * part.cycle.length;
                    if let Some(active) = player.animation_mut(part.node) {
                        active.set_weight(weight).seek_to(part.cycle.start + into);
                        if supports {
                            on += weight * part.cycle.supported(into);
                            turned += weight * part.cycle.swung;
                            of += weight;
                        }
                    }
                }
                (1.0 - low, 1.0 - dashing)
            };
        let (held_up, held_jog) = lowered(drill.low, drill.ways[2], armed, true);
        let bare = Stances {
            sprint: carried.and_then(|c| c.sprint).or(model.bare.sprint),
            ..model.bare
        };
        let (bare_up, bare_jog) = lowered(bare, [None; 7], 1.0 - armed, false);
        if let Some([held, paced, ran]) = drill.gaits {
            let reach = |part: Part| part.cycle.speed * part.cycle.length;
            let running = if walk + jog > 0.0 {
                jog / (walk + jog)
            } else {
                0.0
            };
            let covered = reach(paced) + (reach(ran) - reach(paced)) * running;
            worn.armed_stride = (worn.armed_stride + dt * figure.speed / covered.max(0.01)).fract();
            let mut plays = fanned(
                paced,
                drill.ways[0],
                walk * held_up,
                worn.armed_stride,
                shares,
            );
            plays.extend(fanned(
                ran,
                drill.ways[1],
                jog * held_up * held_jog,
                worn.armed_stride,
                shares,
            ));
            plays.push((
                held,
                idle * held_up,
                worn.resting % held.cycle.length.max(0.01),
            ));
            for (part, weight, into) in plays {
                if let Some(active) = player.animation_mut(part.node) {
                    active
                        .set_weight(weight * worn.armed)
                        .seek_to(part.cycle.start + into);
                    on += weight * worn.armed * part.cycle.supported(into);
                    turned += weight * worn.armed * part.cycle.swung;
                    of += weight * worn.armed;
                }
            }
        }
        // Whatever plays without a weapon's own sequence, a climb or a swim,
        // has the hand off it.
        worn.swung = if of > 0.0 {
            (turned / of).to_radians() * of.min(1.0)
        } else {
            0.0
        };
        worn.support = if of > 0.0 {
            (on / of) * of.min(1.0)
        } else {
            0.0
        };
        let (idle, walk, jog) = (
            idle * bare_up * (1.0 - worn.armed),
            walk * bare_up * (1.0 - worn.armed),
            jog * bare_up * bare_jog * (1.0 - worn.armed),
        );
        if let Some(active) = player.animation_mut(idle_node) {
            active
                .set_weight(idle)
                .seek_to(idle_cycle.start + worn.resting);
        }
        for (gait, weight) in [(Some(walk_gait), walk), (jog_gait, jog)] {
            if let Some(gait) = gait
                && let Some(active) = player.animation_mut(gait.node)
            {
                active
                    .set_weight(weight)
                    .seek_to(gait.start + worn.stride * gait.length);
            }
        }
    }
}

/// Metres a second a stroke is played for at its own pace: a swimmer's, as
/// `people` paces it.
pub(super) const SWIM_PACE: f32 = 1.3;

/// On a model: how far it is carried up off the figure's feet in the water,
/// where a swimmer's feet are held [`SUBMERGED`] under the surface and the
/// swim and the tread are drawn about the hips and the shoulders.
#[derive(Component, Default, Clone, Copy)]
pub struct Afloat(pub f32);

/// Under the surface a stroking body's hips lie, so its head breaks it, and
/// a treading one's shoulders, so its head stands clear.
pub(super) const STROKING: f32 = 0.08;
pub(super) const TREADING: f32 = 0.0;

/// How far up to carry a model `swimming` and `treading` by those weights.
pub(super) fn floated(swimming: f32, treading: f32) -> f32 {
    swimming * (SUBMERGED - STROKING) + treading * (SUBMERGED - TREADING)
}

/// How much of stroking along and of treading water play for a body `wet`
/// of the way into the water and `moving` of the way from still to on its way.
pub(super) fn swum(wet: f32, moving: f32) -> (f32, f32) {
    let wet = wet.clamp(0.0, 1.0);
    let moving = moving.clamp(0.0, 1.0);
    (wet * moving, wet * (1.0 - moving))
}

/// How much a climb `since` seconds into one `seconds` long plays, and how
/// far through its clip, nought to one: stretched over the climb's own time,
/// eased in from the gaits and back out to them at its ends.
pub(super) fn climbing(since: f32, seconds: f32) -> (f32, f32) {
    let seconds = seconds.max(0.01);
    let weight =
        ease(since / INTO_THE_AIR) * (1.0 - ease((since - seconds + INTO_THE_AIR) / INTO_THE_AIR));
    (weight, (since / seconds).clamp(0.0, 1.0))
}

/// How much of a jump's parts play, each as its weight and seconds into it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Air {
    pub(super) jump: (f32, f32),
    pub(super) fall: (f32, f32),
    pub(super) land: (f32, f32),
}

/// Seconds the body takes to go over into the jump from the ground, from the
/// jump to the fall, and from the landing back to the ground.
pub(super) const INTO_THE_AIR: f32 = 0.1;
pub(super) const INTO_THE_FALL: f32 = 0.15;
pub(super) const OUT_OF_THE_LANDING: f32 = 0.3;
/// Seconds the pose a figure came down in is given over to the landing: at
/// once, the tuck in the air snapped to the landing's first frame.
pub(super) const INTO_THE_LANDING: f32 = 0.15;
/// How much of the landing a figure on its way leaves to its gaits: played
/// whole, it stood in place and the feet slid along the ground under it.
pub(super) const ON_THE_WAY: f32 = 0.75;

/// The hit a figure takes: of those for the side the blow came from, the
/// hardest for a hard one, and the lighter in turn for the rest; a file
/// baked before them has the one hit for every side.
pub(super) fn hit_taken(model: &Model, figure: &Figure) -> Option<Part> {
    let side = match Side::of(figure.struck_from).letter() {
        'f' => 0,
        'b' => 1,
        'l' => 2,
        _ => 3,
    };
    let all = &model.hits[side];
    match figure.struck_hard {
        _ if all.is_empty() => model.acts.get("rifle_hit").copied(),
        true => all.last().copied(),
        false => all
            .get(figure.blows as usize % all.len().saturating_sub(1).max(1))
            .copied(),
    }
}

/// The pose a figure knocked back is carried in: thrown back by a blow from
/// the front, forward by one from behind. One from a side has none, and
/// its hit is played as the body is carried.
pub(super) fn knock_taken(model: &Model, figure: &Figure) -> Option<Part> {
    match Side::of(figure.struck_from) {
        Side::Front => model.knocks[0],
        Side::Back => model.knocks[1],
        Side::Left | Side::Right => None,
    }
}

/// What a blow of `force` does to a figure whose model has a pose to be
/// knocked back in (`knocks`) and a fall to be thrown down by (`falls`): with
/// neither, it is taken standing.
pub(super) fn answered(force: Force, knocks: bool, falls: bool) -> Force {
    match force {
        Force::Floor if falls => Force::Floor,
        Force::Floor | Force::Knock if knocks => Force::Knock,
        Force::Floor | Force::Knock => Force::Light,
        taken => taken,
    }
}

/// Of a stun `into` seconds through one `lasts` long, whose start, hold and
/// end are each that long: the start or the hold, and the end, each as
/// which it is, how much of the stun it has, and seconds into it. The start
/// is played once and the hold looped, then crossed into the end, which
/// ends as the stun does.
pub(super) fn reeling(
    into: f32,
    lasts: f32,
    [start, hold, end]: [f32; 3],
) -> [(usize, f32, f32); 2] {
    let ending = into - (lasts - end);
    let up = ease(ending / COMES_TO);
    let held = match into < start {
        true => (0, 1.0 - up, into),
        false => (1, 1.0 - up, (into - start) % hold.max(0.01)),
    };
    [held, (2, up, ending.max(0.0))]
}

/// Of the deaths a model has, its own and a pack's falls, the one a blow
/// `from` radians counter-clockwise of its facing throws it down by.
pub(super) fn fell_by(model: &Model, from: f32) -> Option<&'static str> {
    let had: Vec<(&'static str, Measure)> = (DEATHS.into_iter())
        .chain(FALLS)
        .filter_map(|name| Some((name, model.part(name)?.cycle)))
        .collect();
    thrown(&had, from)
}

/// Of `falls`, the one that carries the body most nearly away from a blow
/// `from` radians counter-clockwise of its facing, and how nearly, as a
/// cosine.
pub(super) fn carried_from(
    falls: &[(&'static str, Measure)],
    from: f32,
) -> Option<(&'static str, f32)> {
    let pushed = -(Quat::from_rotation_y(from) * Vec3::Z);
    falls
        .iter()
        .map(|(name, fall)| {
            let carried = fall.drifted(fall.length).normalize_or_zero();
            (*name, carried.dot(pushed))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Of `falls`, the one a blow `from` there throws the body down by: one
/// that carries it along the blow, and failing that, as a blow from a side
/// does, one that drops it where it stands.
pub(super) fn thrown(falls: &[(&'static str, Measure)], from: f32) -> Option<&'static str> {
    let (dropped, carried): (Vec<_>, Vec<_>) = falls
        .iter()
        .copied()
        .partition(|(_, fall)| fall.drifted(fall.length).length() < DROPS);
    let along = carried_from(&carried, from);
    match (along, dropped.first()) {
        (Some((name, cosine)), _) if cosine >= ALONG => Some(name),
        (_, Some((name, _))) => Some(name),
        (along, None) => along.map(|(name, _)| name),
    }
}

/// Of the ways of getting up a model has, the one whose start lies most as
/// `death` ends: on the back or on the front.
pub(super) fn rose_by(model: &Model, death: &Measure) -> Option<&'static str> {
    let lies = death.faced.map_or(1.0, |faced| faced[1]);
    GETUPS
        .into_iter()
        .filter_map(|name| {
            let starts = model
                .acts
                .get(name)?
                .cycle
                .faced
                .map_or(0.0, |faced| faced[0]);
            Some((name, (starts - lies).abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(name, _)| name)
}

/// Of the ways of getting up a body down by a pair's sequence may take, the
/// one that lies most as `thrown` ends, and least turned from it: on the back,
/// the front or a side. With radians it is turned to lie so.
pub(super) fn landed_by(model: &Model, thrown: &Measure) -> Option<(&'static str, f32)> {
    let (Some(faced), Some(lies)) = (thrown.faced, thrown.heading) else {
        return None;
    };
    THROWN_UP
        .into_iter()
        .filter_map(|name| {
            let getup = model.part(name)?.cycle;
            let turn = turned(Some(lies), getup.heading);
            let off = (faced[1] - getup.faced?[0]).abs() + turn.abs() / std::f32::consts::FRAC_PI_2;
            Some((name, turn, off))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(name, turn, _)| (name, turn))
}

/// Radians a getting up starting as `rises` is turned to lie as a body
/// ending as `lies` does.
fn turned(lies: Option<[f32; 2]>, rises: Option<[f32; 2]>) -> f32 {
    use std::f32::consts::{PI, TAU};
    match (lies, rises) {
        (Some(lies), Some(rises)) => ((lies[1] - rises[0]).to_radians() + PI).rem_euclid(TAU) - PI,
        _ => 0.0,
    }
}

/// Going down: by a pair's sequence where one throws it, else by the death
/// whose fall carries it away from the blow.
fn goes_down(model: &Model, figure: &mut Figure, worn: &mut Worn) {
    worn.thrown = figure.thrown.is_some();
    worn.fell = figure
        .thrown
        .take()
        .or_else(|| fell_by(model, figure.struck_from));
    let Some(fell) = worn
        .fell
        .filter(|_| worn.thrown)
        .and_then(|f| model.part(f))
    else {
        return;
    };
    (worn.rose, worn.turned_up) = match landed_by(model, &fell.cycle) {
        Some((getup, turn)) => (Some(getup), turn),
        None => {
            let getup = rose_by(model, &fell.cycle);
            let rises = getup
                .and_then(|g| model.part(g))
                .and_then(|g| g.cycle.heading);
            (getup, turned(fell.cycle.heading, rises))
        }
    };
}

/// A figure down is given the death it fell by; getting up, it is moved to
/// where the fall carried the body and set getting up there, turned as the
/// body lies; stood, it faces as the body does.
pub(super) fn rise(
    models: Res<Models>,
    mut figures: Query<(&mut Figure, &mut Transform, &mut Worn)>,
) {
    for (mut figure, mut place, mut worn) in &mut figures {
        let Some(model) = models.0.get(&worn.cast) else {
            continue;
        };
        // A blow is answered once, by what the model has to play; one not
        // answered while it is fresh is let go.
        if figure.struck_force > Force::Hard {
            let knocks = model.knocks.iter().any(Option::is_some);
            let force = match figure.struck < 0.25 {
                true => answered(figure.struck_force, knocks, !model.falls.is_empty()),
                false => Force::Light,
            };
            figure.struck_force = Force::Light;
            let down_or_held =
                figure.fallen.is_some() || figure.getting_up.is_some() || figure.gripped.is_some();
            match force {
                Force::Floor if figure.fallen.is_none() || figure.floored => {
                    figure.fallen = Some(0.0);
                    figure.floored = true;
                    figure.knocked = None;
                }
                Force::Knock if !down_or_held => {
                    figure.knocked = Some(0.0);
                    figure.struck_hard = true;
                }
                _ => {}
            }
        }
        // A stun is as long at least as going down into it and coming up
        // out of it, and one the model cannot play is none.
        if let Some((into, lasts)) = figure.stunned {
            let least = model
                .stun
                .map(|[start, _, end]| start.cycle.length + end.cycle.length);
            match least {
                None => figure.stunned = None,
                Some(least) if lasts < least => figure.stunned = Some((into, least)),
                Some(_) => {}
            }
        }
        // Floored, it lies a while once the fall has played, and gets up.
        if figure.floored {
            let played = worn
                .fell
                .and_then(|fall| match worn.thrown {
                    true => Some(model.grips.get(fall)?.lands + LANDS_IN),
                    false => Some(model.part(fall)?.cycle.length),
                })
                .unwrap_or(0.0);
            match figure.fallen {
                Some(into) if into < played + FLOORED => {}
                _ => {
                    figure.fallen = None;
                    figure.floored = false;
                }
            }
        }
        match (figure.fallen, worn.fell, figure.getting_up) {
            // Down again while getting up, it falls afresh from where it is.
            (Some(_), Some(_), _) if worn.risen => {
                let stirred = match worn.thrown {
                    true => 1.0,
                    false => figure.getting_up.map_or(1.0, |into| ease(into / STIRS)),
                };
                figure.yaw += worn.turned_up * stirred;
                worn.letting_go = match (figure.getting_up, worn.rose) {
                    (Some(into), Some(getup)) => model.part(getup).map(|part| {
                        let (from, stood) = part.cycle.rising();
                        (
                            getup,
                            from + into,
                            stirred * ease((stood - into) / 0.4),
                            0.0,
                        )
                    }),
                    _ => None,
                };
                figure.getting_up = None;
                worn.turned_up = 0.0;
                worn.risen = false;
                worn.rose = None;
                goes_down(model, &mut figure, &mut worn);
            }
            (Some(_), None, _) => goes_down(model, &mut figure, &mut worn),
            (None, Some(death), None) if !worn.risen => {
                let death = model.part(death).map(|part| part.cycle);
                if !worn.thrown {
                    worn.rose = death.and_then(|death| rose_by(model, &death));
                }
                let getup = worn
                    .rose
                    .and_then(|getup| model.part(getup))
                    .map(|part| part.cycle);
                if let Some(death) = death {
                    let facing = Quat::from_rotation_y(figure.yaw + FACING);
                    place.translation += facing * death.drifted(death.length);
                }
                if !worn.thrown {
                    worn.turned_up =
                        turned(death.and_then(|d| d.heading), getup.and_then(|g| g.heading));
                }
                worn.risen = true;
                figure.getting_up = getup.map(|_| 0.0);
            }
            (None, Some(_), Some(into)) if worn.risen => {
                let stood = worn
                    .rose
                    .and_then(|getup| model.part(getup))
                    .map_or(0.0, |getup| getup.cycle.rising().1);
                if into >= stood {
                    figure.getting_up = None;
                    figure.yaw += worn.turned_up;
                    worn.turned_up = 0.0;
                }
            }
            (None, Some(_), None) if worn.risen => {
                figure.yaw += worn.turned_up;
                worn.turned_up = 0.0;
                worn.risen = false;
                worn.thrown = false;
                worn.fell = None;
                worn.rose = None;
            }
            _ => {}
        }
    }
}

pub(super) fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What of a jump plays for a figure `aloft` seconds off the ground, or
/// `landed` seconds back on it after `flew` seconds up. Off the ground: the
/// jump, then the fall looped. Back on it: the pose it came down in, given
/// over in [`INTO_THE_LANDING`] to the landing, which is given back to the
/// gaits over its last [`OUT_OF_THE_LANDING`], and mostly left to them by a
/// figure `moving`. Whatever was not exported is left to the part before it.
pub(super) fn in_the_air(
    aloft: Option<f32>,
    landed: Option<(f32, f32)>,
    jump: f32,
    fall: bool,
    land: bool,
    moving: f32,
    lasts: f32,
) -> Air {
    if let Some(t) = aloft {
        let up = ease(t / INTO_THE_AIR);
        let falling = match fall {
            true => ease((t - jump) / INTO_THE_FALL + 1.0),
            false => 0.0,
        };
        let jumping = match jump > 0.0 {
            true => up * (1.0 - falling),
            false => 0.0,
        };
        return Air {
            jump: (jumping, t),
            fall: (up * falling, (t - jump + INTO_THE_FALL).max(0.0)),
            land: (0.0, 0.0),
        };
    }
    let Some((t, flew)) = landed else {
        return Air::default();
    };
    let came_down = in_the_air(Some(flew), None, jump, fall, land, moving, lasts);
    let held = 1.0 - ease(t / INTO_THE_LANDING);
    let out = 1.0 - ease((t - lasts + OUT_OF_THE_LANDING) / OUT_OF_THE_LANDING);
    let landing = match land {
        true => (1.0 - held) * out * (1.0 - ON_THE_WAY * moving.clamp(0.0, 1.0)),
        false => 0.0,
    };
    Air {
        jump: (came_down.jump.0 * held, came_down.jump.1),
        fall: (came_down.fall.0 * held, came_down.fall.1),
        land: (landing, t),
    }
}

/// Unreal writes up to eight bone weights a vertex, in two sets of four; bevy
/// reads the first set only. A vertex whose weight was mostly in the second
/// summed to well under one, its skinned `w` shrank, and the perspective
/// divide threw it at the camera in spikes (the shadow, orthographic, looked
/// right). The four kept are scaled back to one.
pub(super) fn settle_weights(
    mut events: MessageReader<AssetEvent<Mesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for event in events.read() {
        let AssetEvent::LoadedWithDependencies { id } = event else {
            continue;
        };
        let Some(mut mesh) = meshes.get_mut(*id) else {
            continue;
        };
        let Some(VertexAttributeValues::Float32x4(weights)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_JOINT_WEIGHT)
        else {
            continue;
        };
        for w in weights.iter_mut() {
            let sum: f32 = w.iter().sum();
            if sum > 1e-6 && (sum - 1.0).abs() > 1e-4 {
                *w = w.map(|v| v / sum);
            }
        }
    }
}
