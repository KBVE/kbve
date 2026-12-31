//! The weapon a figure carries: slung, drawn, aimed, braced, stowed and let fall.

use crate::actors::figure::Figure;
use bevy::gltf::GltfMeshName;
use bevy::mesh::VertexAttributeValues;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::world_serialization::WorldInstanceReady;

use super::*;

/// On a figure: the weapon its outfit brought, slung on its back or drawn
/// into its right hand.
#[derive(Component)]
pub struct Weapon {
    pub drawn: bool,
    /// How its holder holds it, of the ways the holder has sequences for.
    pub firearm: Firearm,
    /// Put on the back for now, whatever is wanted of it: to climb, which
    /// takes both hands.
    pub(super) away: bool,
    /// Let go of: lying where it fell, its holder down.
    pub(super) dropped: bool,
    /// What the weapon's mesh is skinned to in place of a bone: a node of
    /// its own, set under the back's bone or the hand's.
    pub(super) socket: Entity,
    pub(super) back: Entity,
    pub(super) hand: Entity,
    /// Where the socket sits under the hand for the weapon to lie in it.
    pub(super) held: Transform,
    /// Where the left wrist goes for that hand to hold the forend, as the
    /// socket sees it, and the arm that reaches there: upper, lower, hand.
    pub(super) fore: Vec3,
    /// How that hand is turned to lie there, as the socket sees it.
    pub(super) cupped: Quat,
    pub(super) reach: Option<[Entity; 3]>,
    /// The end of its barrel, as the socket sees it.
    pub(super) muzzle: Vec3,
    /// The way its barrel points, as the socket sees it.
    pub(super) bore: Vec3,
    /// The back from the waist up, which bends to aim it.
    pub(super) spine: Vec<Entity>,
    /// That hand's finger joints, each turned as it closes on what it holds.
    pub(super) fingers: Vec<(Entity, Quat)>,
    /// How it is held this frame, measured once it is posed.
    pub gauged: Gauged,
}

/// Of a drawn weapon, posed: radians its barrel is off the line aimed along,
/// while sighting, and metres the left wrist is off the forend, while the
/// sequences have that hand on it. The aim is the one a figure without an
/// eye takes, along its facing raised by its aim.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gauged {
    pub off_aim: Option<f32>,
    pub gap: Option<f32>,
}

/// Where a weapon is held, as `bake/outfit_to_glb.py` measured it: in the
/// weapon's own frame, metres from its middle toward the muzzle and off its
/// line toward its underside, for the grip and for the forend; and how far
/// behind the middle its butt ends.
#[derive(serde::Deserialize, Clone)]
pub(super) struct Holds {
    pub(super) grip: [f32; 2],
    pub(super) fore: [f32; 2],
    pub(super) butt: f32,
    /// The left hand closed on that magazine, as `bake/hand_holds.py` worked
    /// it out for this character's hand.
    #[serde(default)]
    pub(super) left: Option<Closed>,
}

/// A hand on a weapon: its wrist in the weapon's frame, metres; its turn in
/// that frame; and each finger joint's own turn, by the joint's name.
#[derive(serde::Deserialize, Clone)]
pub(super) struct Closed {
    pub(super) wrist: [f32; 3],
    pub(super) hand: [f32; 4],
    pub(super) joints: std::collections::HashMap<String, [f32; 4]>,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct Carried {
    #[serde(default)]
    pub(super) items: std::collections::HashMap<String, Holds>,
}

/// Where the sequences hold a weapon: the mannequin's `weapon_r`, which
/// they keep still in the right hand, a few centimetres off its wrist and
/// turned as the hand is. In the hand's frame the muzzle is along -X and the
/// weapon's underside along -Z. The skeleton is in centimetres.
pub(super) const WEAPON_R: Vec3 = Vec3::new(0.2, -3.4, -0.4);
pub(super) const PER_METRE: f32 = 100.0;
/// Metres of stock the sequences have room for behind the grip: they were
/// made with a carbine. A longer stock is slid forward by what it is over,
/// the hand closing a little behind the grip, or its butt is in the shoulder.
pub(super) const STOCK: f32 = 0.18;
/// With no hand worked out for a weapon, where the left wrist goes for the
/// point the bake gives it: back a palm's length and to the holder's left of
/// it, metres.
pub(super) const BESIDE: Vec3 = Vec3::new(-0.09, 0.0, 0.045);

pub(super) fn held(lies: Transform, holds: &Holds, firearm: Firearm) -> Transform {
    let turned = Mat3::from_cols(Vec3::NEG_X, Vec3::NEG_Z, Vec3::NEG_Y);
    // A sidearm has no shoulder to clear: the hand is on its grip.
    let slid = match firearm {
        Firearm::Rifle => (holds.grip[0] - holds.butt - STOCK).max(0.0),
        Firearm::Pistol => 0.0,
    };
    let grip = Vec2::new(holds.grip[0] - slid, holds.grip[1]) * PER_METRE;
    let wanted = Mat4::from_rotation_translation(
        Quat::from_mat3(&turned),
        WEAPON_R - turned * Vec3::new(grip.x, grip.y, 0.0),
    );
    Transform::from_matrix(wanted * lies.to_matrix().inverse())
}

/// A weapon's own frame among points: its middle, its long axis toward the
/// muzzle, and across it toward its underside. By its shape, as
/// `bake/outfit_to_glb.py` measures its holds: the underside is toward
/// whatever between the ends stands furthest off the line, the grip, and
/// the muzzle is the end further from it.
pub(super) fn lie(points: &[Vec3]) -> Option<Transform> {
    if points.len() < 3 {
        return None;
    }
    let middle = points.iter().sum::<Vec3>() / points.len() as f32;
    let mut along = Vec3::X;
    for _ in 0..32 {
        let next: Vec3 = points
            .iter()
            .map(|p| (*p - middle) * (*p - middle).dot(along))
            .sum();
        along = next.try_normalize()?;
    }
    let reach = |p: &Vec3| (*p - middle).dot(along);
    let off = |p: &Vec3| (*p - middle) - along * reach(p);
    let (least, most) = points
        .iter()
        .map(reach)
        .fold((f32::MAX, f32::MIN), |(lo, hi), r| (lo.min(r), hi.max(r)));
    let tenth = 0.1 * (most - least);
    let grip = points
        .iter()
        .filter(|p| reach(p) > least + 1.5 * tenth && reach(p) < most - 1.5 * tenth)
        .max_by(|a, b| off(a).length_squared().total_cmp(&off(b).length_squared()))?;
    let under = off(grip).try_normalize()?;
    let along = match most - reach(grip) < reach(grip) - least {
        true => -along,
        false => along,
    };
    Some(Transform {
        translation: middle,
        rotation: Quat::from_mat3(&Mat3::from_cols(along, under, along.cross(under))),
        scale: Vec3::ONE,
    })
}

/// An outfit's carried thing given a socket: its mesh is skinned wholly to
/// one bone of the back, and that one joint of its skin is moved onto a node
/// of its own, which then sits under the back or the hand.
#[allow(clippy::too_many_arguments)]
pub(crate) fn arm(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    joints: Query<&Joints>,
    names: Query<&Name>,
    items: Query<(&GltfMeshName, &Mesh3d)>,
    mut skins: Query<&mut SkinnedMesh>,
    pieces: Query<&crate::items::gear::WornPiece>,
    meshes: Res<Assets<Mesh>>,
    binds: Res<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    kinds: Option<Res<crate::items::kinds::ItemDefs>>,
    models: Res<Models>,
    worn: Query<&Worn>,
) {
    let Ok(model) = parents.get(ready.entity).map(|of| of.parent()) else {
        return;
    };
    let (Ok(Joints(body)), Ok(figure)) = (joints.get(model), parents.get(model)) else {
        return;
    };
    let Some(&hand) = body.get("hand_r") else {
        return;
    };
    for part in children.iter_descendants(ready.entity) {
        let Ok((name, mesh)) = items.get(part) else {
            continue;
        };
        if !name.0.starts_with("item_") {
            continue;
        }
        let (Ok(mut skin), Some(mesh)) = (skins.get_mut(part), meshes.get(&mesh.0)) else {
            continue;
        };
        let (
            Some(VertexAttributeValues::Uint16x4(bones)),
            Some(VertexAttributeValues::Float32x3(places)),
        ) = (
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX),
            mesh.attribute(Mesh::ATTRIBUTE_POSITION),
        )
        else {
            continue;
        };
        let Some(bone) = bones.first().map(|b| b[0] as usize) else {
            continue;
        };
        let (Some(bind), Some(&joint)) = (
            binds.get(&skin.inverse_bindposes).and_then(|b| b.get(bone)),
            skin.joints.get(bone),
        ) else {
            continue;
        };
        let Some(&back) = names.get(joint).ok().and_then(|n| body.get(n.as_str())) else {
            continue;
        };
        // As the bone sees it, which is how the socket will.
        let seen: Vec<Vec3> = places
            .iter()
            .map(|p| bind.transform_point3(Vec3::from_array(*p)))
            .collect();
        let Some(lies) = lie(&seen) else {
            continue;
        };
        let socket = commands
            .spawn((Transform::IDENTITY, Visibility::default(), ChildOf(back)))
            .id();
        skin.joints[bone] = socket;
        let drawn = crate::base::dev::get("RENTEARTH_DRAWN").is_some_and(|v| v == "1");
        // Held as its outfit's manifest says, as measured on this character.
        let holds = pieces
            .get(ready.entity)
            .ok()
            .and_then(|piece| {
                let carried: Carried = crate::base::kept::read(&piece.manifest)?;
                carried.items.get(name.0.strip_prefix("item_")?).cloned()
            })
            .unwrap_or(Holds {
                grip: [-0.3, 0.07],
                fore: [0.05, 0.05],
                butt: -0.5,
                left: None,
            });
        // `RENTEARTH_FORE=along,under` tries another hold for the left hand.
        let tried: Vec<f32> = crate::base::dev::get("RENTEARTH_FORE")
            .map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect())
            .unwrap_or_default();
        let fore = match tried[..] {
            [along, under] => [along, under],
            _ => holds.fore,
        };
        // A left hand's bone runs along +X to its fingers, its palm faces
        // +Y and its little finger's edge +Z: with no hand worked out it is
        // laid fingers forward, palm to the holder's right, that edge down.
        let (wrist, turned) = match &holds.left {
            Some(closed) => (Vec3::from(closed.wrist), Quat::from_array(closed.hand)),
            None => (
                Vec3::new(fore[0], fore[1] * 0.75, 0.0) + BESIDE,
                Quat::from_mat3(&Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y)),
            ),
        };
        let fingers = holds
            .left
            .iter()
            .flat_map(|closed| &closed.joints)
            .filter_map(|(joint, turn)| Some((*body.get(joint.as_str())?, Quat::from_array(*turn))))
            .collect();
        let reach = ["upperarm_l", "lowerarm_l", "hand_l"].map(|bone| body.get(bone).copied());
        // Held as its item's row says, if its holder has the sequences to.
        let firearm = (pieces.get(ready.entity).ok())
            .zip(kinds.as_ref())
            .and_then(|(piece, kinds)| kinds.piece(&piece.outfit, piece.slot))
            .zip(worn.get(figure.parent()).ok())
            .map_or(Firearm::Rifle, |(kind, worn)| {
                models.held_as(&worn.cast, kind.firearm)
            });
        commands.entity(figure.parent()).insert(Weapon {
            gauged: Gauged::default(),
            drawn,
            firearm,
            away: false,
            dropped: false,
            socket,
            back,
            hand,
            held: held(lies, &holds, firearm),
            fore: lies.transform_point(wrist * PER_METRE),
            cupped: lies.rotation * turned,
            fingers,
            bore: lies.rotation * Vec3::X,
            // The furthest of it along its line.
            muzzle: lies.transform_point(
                Vec3::X
                    * seen
                        .iter()
                        .map(|p| (lies.rotation.inverse() * (*p - lies.translation)).x)
                        .fold(0.0, f32::max),
            ),
            spine: ["spine_02", "spine_03", "spine_04", "spine_05"]
                .iter()
                .filter_map(|bone| body.get(*bone).copied())
                .collect(),
            reach: match reach {
                [Some(upper), Some(lower), Some(hand)] => Some([upper, lower, hand]),
                _ => None,
            },
        });
        info!("model: {} slung on {:?}", name.0, names.get(back).ok());
    }
}

pub(super) fn sling(
    mut commands: Commands,
    weapons: Query<&Weapon, Changed<Weapon>>,
    seen: Query<&GlobalTransform>,
    mut places: Query<&mut Transform>,
) {
    for weapon in &weapons {
        // Let go of, it is no bone's: left where it was in the world, to
        // fall from there.
        if weapon.dropped {
            if let (Ok(at), Ok(mut place)) =
                (seen.get(weapon.socket), places.get_mut(weapon.socket))
            {
                *place = at.compute_transform();
                commands
                    .entity(weapon.socket)
                    .remove::<ChildOf>()
                    .insert(Dropped {
                        going: Vec3::new(0.0, -0.5, 0.0),
                        turning: 2.5,
                        bore: weapon.bore,
                    });
            }
            continue;
        }
        commands.entity(weapon.socket).remove::<Dropped>();
        let under = match weapon.up() {
            true => weapon.hand,
            false => weapon.back,
        };
        commands.entity(weapon.socket).insert(ChildOf(under));
        if let Ok(mut place) = places.get_mut(weapon.socket) {
            *place = match weapon.up() {
                true => weapon.held,
                false => Transform::IDENTITY,
            };
        }
    }
}

/// Radians a weapon is aimed off level at most, up or down.
pub(super) const AIMS: f32 = 0.9;
/// Radians at most the back is turned to bring a barrel onto its aim: a
/// quarter turn. Stepping to the left at a walk the hips swing a sighted
/// weapon 81 degrees off, at a jog 61.
pub(super) const BROUGHT_ROUND: f32 = std::f32::consts::FRAC_PI_2;
/// Metres off that the player's weapon is aimed at what the sight is on.
pub(super) const SIGHTED_AT: f32 = 60.0;

/// A drawn weapon aimed where its holder looks, up or down: the back bent
/// from the waist, each of its bones by its share about the holder's right,
/// which carries the arms, the head and the weapon with it and leaves the
/// legs their stride. The mannequin's own aimed poses are kept as what they
/// add to another pose, without the skeleton's own lengths, and are not to
/// be borrowed as its sequences are.
pub(super) fn aim(
    figures: Query<(&Figure, &Weapon, &Worn, Has<crate::actors::people::Player>)>,
    eye: Query<&GlobalTransform, With<crate::actors::camera::Eye>>,
    mut places: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    for (figure, weapon, worn, played) in &figures {
        // Sighting, the barrel is measured and brought onto the aim, by
        // however much the sequences playing have it off: carried low in a
        // walk it was at the floor, and the shot went where the eye looked.
        let onto = (worn.steady * worn.armed > 1e-3 && weapon.up())
            .then(|| {
                // The barrel's own line, not the line to its end from
                // where the weapon is hung, which is under the stock: taken
                // for the barrel, that had it aimed over the mark.
                let hung = places.p0().compute_global_transform(weapon.socket).ok()?;
                let barrel = hung
                    .affine()
                    .transform_vector3(weapon.bore)
                    .try_normalize()?;
                let ahead = Vec3::new(-figure.yaw.sin(), 0.0, -figure.yaw.cos());
                let lift = figure.aim.clamp(-AIMS, AIMS);
                // The player's is aimed at what the sight in the middle of
                // the screen is on, far off, from where the barrel ends:
                // the eye is over the shoulder, not behind the barrel.
                let wanted = match (played, eye.single()) {
                    (true, Ok(eye)) => (eye.translation() + eye.forward() * SIGHTED_AT
                        - hung.transform_point(weapon.muzzle))
                    .try_normalize()?,
                    _ => ahead * lift.cos() + Vec3::Y * lift.sin(),
                };
                let round = Quat::from_rotation_arc(barrel, wanted);
                let (axis, angle) = round.to_axis_angle();
                Some(Quat::from_axis_angle(axis, angle.min(BROUGHT_ROUND)))
            })
            .flatten();
        let lifted = figure.aim.clamp(-AIMS, AIMS) * worn.armed;
        // And back round by what the sequences playing swing the weapon off
        // where it aims, as the bake measured them.
        let back = -worn.swung * worn.armed;
        if !weapon.up()
            || (lifted.abs() < 1e-3 && back.abs() < 1e-3 && onto.is_none())
            || weapon.spine.is_empty()
        {
            continue;
        }
        // To the right of the way it faces.
        let right = Vec3::new(figure.yaw.cos(), 0.0, -figure.yaw.sin());
        let share = 1.0 / weapon.spine.len() as f32;
        let bent = Quat::from_axis_angle(Vec3::Y, back * share)
            * Quat::from_axis_angle(right, lifted * share);
        let bent = match onto {
            Some(round) => bent.slerp(Quat::IDENTITY.slerp(round, share), worn.steady * worn.armed),
            None => bent,
        };
        let seen = places.p0();
        let turns: Vec<(Entity, Quat)> = weapon
            .spine
            .iter()
            .filter_map(|bone| {
                let (_, turn, _) = seen
                    .compute_global_transform(*bone)
                    .ok()?
                    .to_scale_rotation_translation();
                Some((*bone, turn.inverse() * bent * turn))
            })
            .collect();
        let mut set = places.p1();
        for (bone, turn) in turns {
            if let Ok(mut place) = set.get_mut(bone) {
                place.rotation *= turn;
            }
        }
    }
}

/// The left arm bent to put its hand on a drawn weapon's forend. The
/// sequences were made with another weapon in the hands, shorter and held
/// by other points, and played as they are the left hand closes on air
/// beside this one. Shoulder, elbow and wrist are a triangle of two known
/// sides: the wrist is set where the forend is, the elbow kept to the side
/// of the arm it was already on, and the hand turned to lie under it. After the sequences have posed the arm and before the pose is
/// carried down the skeleton.
pub(super) fn gauge(mut weapons: Query<(&Figure, &mut Weapon, &Worn)>, places: TransformHelper) {
    for (figure, mut weapon, worn) in &mut weapons {
        let mut gauged = Gauged::default();
        if let (true, Ok(socket)) = (weapon.up(), places.compute_global_transform(weapon.socket)) {
            if worn.steady * worn.armed > 0.9
                && let Some(barrel) = socket
                    .affine()
                    .transform_vector3(weapon.bore)
                    .try_normalize()
            {
                let lift = figure.aim.clamp(-AIMS, AIMS);
                let ahead = Vec3::new(-figure.yaw.sin(), 0.0, -figure.yaw.cos());
                gauged.off_aim =
                    Some(barrel.angle_between(ahead * lift.cos() + Vec3::Y * lift.sin()));
            }
            if worn.armed * worn.support > 0.9
                && let Some([.., hand]) = weapon.reach
                && let Ok(wrist) = places.compute_global_transform(hand)
            {
                gauged.gap = Some(
                    wrist
                        .translation()
                        .distance(socket.transform_point(weapon.fore)),
                );
            }
        }
        if weapon.gauged != gauged {
            weapon.gauged = gauged;
        }
    }
}

pub(super) fn support(
    weapons: Query<(&Weapon, &Worn)>,
    parents: Query<&ChildOf>,
    mut places: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    for (weapon, worn) in &weapons {
        let Some([upper, lower, hand]) = weapon.reach else {
            continue;
        };
        let held = worn.armed * worn.support;
        if !weapon.up() || held <= 0.0 {
            continue;
        }
        let Ok(above) = parents.get(upper).map(|of| of.parent()) else {
            continue;
        };
        let seen = places.p0();
        let (Ok(above), Ok(a), Ok(b), Ok(c), Ok(socket)) = (
            seen.compute_global_transform(above),
            seen.compute_global_transform(upper),
            seen.compute_global_transform(lower),
            seen.compute_global_transform(hand),
            seen.compute_global_transform(weapon.socket),
        ) else {
            continue;
        };
        let (shoulder, elbow, wrist) = (a.translation(), b.translation(), c.translation());
        let wanted = socket.transform_point(weapon.fore);
        let (first, second) = (shoulder.distance(elbow), elbow.distance(wrist));
        let Ok(toward) = Dir3::new(wanted - shoulder) else {
            continue;
        };
        let far = shoulder
            .distance(wanted)
            .min(first + second - 1e-4)
            .max((first - second).abs() + 1e-4);
        // The elbow stays on the side of the line it was on.
        let out = (elbow - shoulder) - *toward * (elbow - shoulder).dot(*toward);
        let Some(out) = out.try_normalize() else {
            continue;
        };
        let along = (first * first + far * far - second * second) / (2.0 * far);
        let bent =
            shoulder + *toward * along + out * (first * first - along * along).max(0.0).sqrt();
        let reached = shoulder + *toward * far;
        let (_, upper_turn, _) = a.to_scale_rotation_translation();
        let (_, lower_turn, _) = b.to_scale_rotation_translation();
        let (_, socket_turn, _) = socket.to_scale_rotation_translation();
        let hand_turn = socket_turn * weapon.cupped;
        let (_, above_turn, _) = above.to_scale_rotation_translation();
        let swung = Quat::from_rotation_arc(
            (elbow - shoulder).normalize(),
            (bent - shoulder).normalize(),
        );
        let upper_now = swung * upper_turn;
        let folded = Quat::from_rotation_arc(
            (swung * (wrist - elbow)).normalize(),
            (reached - bent).normalize(),
        );
        let lower_now = folded * swung * lower_turn;
        let mut set = places.p1();
        for (bone, turn) in [
            (upper, above_turn.inverse() * upper_now),
            (lower, upper_now.inverse() * lower_now),
            (hand, lower_now.inverse() * hand_turn),
        ] {
            if let Ok(mut place) = set.get_mut(bone) {
                place.rotation = place.rotation.slerp(turn, held);
            }
        }
        // The sequences leave that hand open, as on a forend; round a
        // magazine its fingers close.
        for &(joint, turn) in &weapon.fingers {
            if let Ok(mut place) = set.get_mut(joint) {
                place.rotation = place.rotation.slerp(turn, held);
            }
        }
    }
}

impl Weapon {
    /// Whether it is in the hands.
    pub(super) fn up(&self) -> bool {
        self.drawn && !self.away && !self.dropped
    }

    pub fn in_hand(&self) -> bool {
        self.up()
    }

    /// The node it is hung on and, as that sees it, the end of its barrel.
    pub fn muzzle(&self) -> (Entity, Vec3) {
        (self.socket, self.muzzle)
    }
}

/// A weapon goes on the back for a climb and comes off it after: the hands
/// reach for what is climbed. The set's own climbs with a rifle keep both
/// hands on it the whole way up, and are not used.
pub(super) fn stow(mut figures: Query<(&Figure, &mut Weapon)>) {
    for (figure, mut weapon) in &mut figures {
        let away = figure.climb.is_some();
        if weapon.away != away {
            weapon.away = away;
        }
        // One going down lets go of what it has in its hands, a moment into
        // the fall, and has it again when it is up: held on, the weapon
        // stood up out of the hand of a figure lying on the ground.
        let dropped = match figure.fallen {
            Some(since) => weapon.dropped || (since > LETS_GO && weapon.up()),
            None => false,
        };
        if weapon.dropped != dropped {
            weapon.dropped = dropped;
        }
    }
}

/// Seconds into going down that the hands let go.
pub(super) const LETS_GO: f32 = 0.3;

/// A weapon let go of: how it goes and turns until it lies, and the way
/// its barrel points as it sees itself.
#[derive(Component)]
pub(super) struct Dropped {
    pub(super) going: Vec3,
    pub(super) turning: f32,
    pub(super) bore: Vec3,
}

/// A dropped weapon falls to what is under it and lies there, its barrel
/// along the ground.
pub(super) fn lie_dropped(
    time: Res<Time>,
    solids: Option<crate::places::solid::Solids>,
    mut dropped: Query<(&mut Dropped, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (mut weapon, mut place) in &mut dropped {
        if weapon.going == Vec3::ZERO {
            continue;
        }
        weapon.going.y -= 15.0 * dt;
        place.translation += weapon.going * dt;
        let spin = weapon.turning * dt;
        place.rotate_local_z(spin);
        let at = place.translation;
        let ground = crate::world::terrain::height(at.x, at.z);
        let floor = solids
            .as_ref()
            .and_then(|solids| solids.top(at.xz(), at.y + 0.3))
            .map_or(ground, |top| top.max(ground))
            + 0.05;
        if at.y <= floor {
            place.translation.y = floor;
            weapon.going = Vec3::ZERO;
            let points = place.rotation * weapon.bore;
            if let Some(flat) = Vec3::new(points.x, 0.0, points.z).try_normalize() {
                place.rotation = Quat::from_rotation_arc(points.normalize(), flat) * place.rotation;
            }
        }
    }
}

/// X draws the player's weapon, and slings it again; not one laid on a
/// table.
pub(super) fn draw(
    keys: Res<ButtonInput<KeyCode>>,
    mut weapons: Query<
        &mut Weapon,
        (
            With<crate::actors::people::Player>,
            Without<crate::items::tabletop::RifleLaid>,
        ),
    >,
) {
    if keys.just_pressed(KeyCode::KeyX) {
        for mut weapon in &mut weapons {
            weapon.drawn = !weapon.drawn;
        }
    }
}
