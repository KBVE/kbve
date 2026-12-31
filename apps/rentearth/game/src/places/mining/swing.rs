//! The pick in a miner's hands and the swing of it: both arms bent, over
//! whatever the body is doing, to raise it overhead and bring it down.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::work::{LANDS, Mining, SWING};
use crate::actors::figure::Figure;
use crate::actors::model::Joints;

/// Metres of haft, and how far from its head's end the right hand has it,
/// and the left below that.
const HAFT: f32 = 0.82;
const HELD: f32 = 0.46;
const BELOW: f32 = 0.27;
/// Metres from between the shoulders the right hand is held.
const OUT: f32 = 0.44;
/// Degrees the hands and the haft stand over the level, raised and landed.
const RAISED: (f32, f32) = (58.0, 138.0);
const LANDED: (f32, f32) = (-48.0, 22.0);
/// Degrees the back bends to a blow.
const BEND: f32 = 20.0;
/// Where a right hand closes on a thing, off its wrist (`cooking::GRIP`).
const GRIP: Vec3 = Vec3::new(0.002, -0.034, -0.004);

/// On a miner once found: their joints, and the pick hung in their hand.
#[derive(Component)]
pub struct Gripped {
    pick: Entity,
    arms: [[Entity; 4]; 2],
    back: Option<(Entity, Entity)>,
}

#[derive(Resource)]
pub struct Pick {
    wood: (Handle<Mesh>, Handle<StandardMaterial>),
    steel: (Handle<Mesh>, Handle<StandardMaterial>),
}

pub fn forge(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Pick {
        wood: (
            meshes.add(Cylinder::new(0.017, HAFT).mesh().resolution(10)),
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.36, 0.23, 0.13),
                perceptual_roughness: 0.8,
                ..default()
            }),
        ),
        steel: (
            meshes.add(head()),
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.42, 0.43, 0.45),
                perceptual_roughness: 0.42,
                metallic: 0.9,
                ..default()
            }),
        ),
    });
}

/// The pick's head about the haft's top: a point curving out along +z and a
/// broader one behind, the haft along y.
fn head() -> Mesh {
    // Along z, how it droops, and half its height and width.
    const RINGS: [(f32, f32, f32, f32); 7] = [
        (-0.2, -0.05, 0.006, 0.03),
        (-0.12, -0.018, 0.016, 0.022),
        (-0.03, 0.0, 0.032, 0.024),
        (0.03, 0.0, 0.032, 0.024),
        (0.12, -0.014, 0.02, 0.016),
        (0.21, -0.05, 0.012, 0.011),
        (0.29, -0.105, 0.002, 0.002),
    ];
    let corners = |(z, y, high, wide): (f32, f32, f32, f32)| {
        [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
            .map(|(x, up)| Vec3::new(x * wide, y + up * high, z))
    };
    let (mut places, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    let mut face = |four: [Vec3; 4], middle: Vec3| {
        let mut normal = (four[1] - four[0]).cross(four[3] - four[0]);
        if normal.length_squared() < 1e-14 {
            normal = (four[2] - four[1]).cross(four[3] - four[1]);
        }
        let normal = normal.normalize_or(Vec3::Y);
        let inward = normal.dot(four[0] + four[2] - middle * 2.0) < 0.0;
        let from = places.len() as u32;
        places.extend(four);
        normals.extend([if inward { -normal } else { normal }; 4]);
        let turn: [u32; 6] = match inward {
            true => [0, 2, 1, 0, 3, 2],
            false => [0, 1, 2, 0, 2, 3],
        };
        indices.extend(turn.map(|n| from + n));
    };
    for pair in RINGS.windows(2) {
        let (a, b) = (corners(pair[0]), corners(pair[1]));
        let middle = (a[0] + a[2] + b[0] + b[2]) / 4.0;
        for k in 0..4 {
            let next = (k + 1) % 4;
            face([a[k], a[next], b[next], b[k]], middle);
        }
    }
    face(corners(RINGS[0]), Vec3::ZERO);
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

/// A miner's pick hung in their right hand, and let go of after.
#[allow(clippy::type_complexity)]
pub fn grip(
    mut commands: Commands,
    pick: Option<Res<Pick>>,
    models: Query<(&Joints, &ChildOf)>,
    parents: Query<&ChildOf>,
    seen: Query<&GlobalTransform>,
    miners: Query<Entity, (With<Mining>, Without<Gripped>)>,
    over: Query<(Entity, &Gripped), Without<Mining>>,
) {
    for (who, gripped) in &over {
        commands.entity(gripped.pick).try_despawn();
        commands.entity(who).remove::<Gripped>();
    }
    let Some(pick) = pick else {
        return;
    };
    for who in &miners {
        let Some((Joints(body), _)) = models.iter().find(|(_, of)| of.parent() == who) else {
            continue;
        };
        let arm = |side: &str| -> Option<[Entity; 4]> {
            let upper = *body.get(&format!("upperarm_{side}"))?;
            Some([
                parents.get(upper).ok()?.parent(),
                upper,
                *body.get(&format!("lowerarm_{side}"))?,
                *body.get(&format!("hand_{side}"))?,
            ])
        };
        let (Some(right), Some(left)) = (arm("r"), arm("l")) else {
            continue;
        };
        let hand = right[3];
        let Ok(scale) = seen.get(hand).map(|g| g.compute_transform().scale.x.abs()) else {
            continue;
        };
        if scale < 1e-6 {
            continue;
        }
        let back = body.get("spine_03").copied().and_then(|spine| {
            let above = parents.get(spine).ok()?.parent();
            Some((above, spine))
        });
        let hung = commands
            .spawn((
                Name::new("pickaxe"),
                Transform {
                    translation: GRIP / scale,
                    rotation: in_hand(),
                    scale: Vec3::splat(1.0 / scale),
                },
                Visibility::default(),
                ChildOf(hand),
                children![
                    (
                        Mesh3d(pick.wood.0.clone()),
                        MeshMaterial3d(pick.wood.1.clone()),
                        Transform::from_xyz(0.0, HELD + 0.03 - HAFT * 0.5, 0.0),
                    ),
                    (
                        Mesh3d(pick.steel.0.clone()),
                        MeshMaterial3d(pick.steel.1.clone()),
                        Transform::from_xyz(0.0, HELD, 0.0),
                    ),
                ],
            ))
            .id();
        commands.entity(who).insert(Gripped {
            pick: hung,
            arms: [right, left],
            back,
        });
    }
}

/// The pick in the right hand's frame: its haft up through the thumb's side,
/// its point out past the knuckles.
fn in_hand() -> Quat {
    Quat::from_mat3(&Mat3::from_cols(Vec3::NEG_Y, Vec3::Z, Vec3::NEG_X))
}

/// How high the pick is `t` seconds into a blow: one raised, nought landed.
pub fn height(t: f32) -> f32 {
    let t = (t / SWING).clamp(0.0, 1.0);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    const TOP: f32 = LANDS - 0.16;
    match t {
        t if t < 0.08 => 0.0,
        t if t < TOP => ease((t - 0.08) / (TOP - 0.08)),
        t if t < LANDS => 1.0 - ((t - TOP) / (LANDS - TOP)).powi(2),
        // It starts back off the rock.
        t => 0.07 * ((t - LANDS) / (1.0 - LANDS) * std::f32::consts::PI).sin(),
    }
}

/// An arm's parent, shoulder, elbow and wrist, where they are.
fn arm(seen: &TransformHelper, bones: [Entity; 4]) -> Option<[GlobalTransform; 4]> {
    let [a, b, c, d] = bones.map(|bone| seen.compute_global_transform(bone).ok());
    Some([a?, b?, c?, d?])
}

/// The turns that bring an arm's wrist to `wanted`, its hand turned `hand`,
/// the elbow `aside`: shoulder, elbow, hand, each in its parent's frame.
fn reach(arm: &[GlobalTransform; 4], wanted: Vec3, hand: Quat, aside: Vec3) -> Option<[Quat; 3]> {
    let [above, a, b, c] = arm;
    let (shoulder, elbow, wrist) = (a.translation(), b.translation(), c.translation());
    let (first, second) = (shoulder.distance(elbow), elbow.distance(wrist));
    let to = (wanted - shoulder).try_normalize()?;
    let far = shoulder
        .distance(wanted)
        .clamp((first - second).abs() + 1e-4, first + second - 1e-4);
    let out = (aside - to * aside.dot(to)).try_normalize()?;
    let along = (first * first + far * far - second * second) / (2.0 * far);
    let bent = shoulder + to * along + out * (first * first - along * along).max(0.0).sqrt();
    let turn = |g: &GlobalTransform| g.to_scale_rotation_translation().1;
    let swung = Quat::from_rotation_arc(
        (elbow - shoulder).normalize(),
        (bent - shoulder).normalize(),
    );
    let upper = swung * turn(a);
    let folded = Quat::from_rotation_arc(
        (swung * (wrist - elbow)).normalize(),
        (shoulder + to * far - bent).normalize(),
    );
    let lower = folded * swung * turn(b);
    Some([
        turn(above).inverse() * upper,
        upper.inverse() * lower,
        lower.inverse() * hand,
    ])
}

pub fn swing(
    miners: Query<(&Mining, &Figure, &Gripped)>,
    mut places: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    for (mining, figure, gripped) in &miners {
        let weight = mining.weight.clamp(0.0, 1.0);
        let weight = weight * weight * (3.0 - 2.0 * weight);
        if weight <= 0.0 {
            continue;
        }
        let up = height(mining.t);
        let ahead = Vec3::new(-figure.yaw.sin(), 0.0, -figure.yaw.cos());
        let right = ahead.cross(Vec3::Y);
        if let Some((above, spine)) = gripped.back
            && let Ok(above) = places.p0().compute_global_transform(above)
        {
            let turn = above.to_scale_rotation_translation().1;
            let bend = (BEND * (1.0 - up) - 0.35 * BEND * up).to_radians() * weight;
            let bend = Quat::from_axis_angle(right, -bend);
            if let Ok(mut place) = places.p1().get_mut(spine) {
                place.rotation = turn.inverse() * bend * turn * place.rotation;
            }
        }
        let seen = places.p0();
        let [Some(r), Some(l)] = gripped.arms.map(|bones| arm(&seen, bones)) else {
            continue;
        };
        let middle = (r[1].translation() + l[1].translation()) * 0.5;
        let between = |(a, b): ((f32, f32), (f32, f32))| {
            let at = Vec2::from(b).lerp(Vec2::from(a), up);
            (at.x.to_radians(), at.y.to_radians())
        };
        let (hands, stands) = between((RAISED, LANDED));
        let along = |angle: f32| ahead * angle.cos() + Vec3::Y * angle.sin();
        let haft = along(stands);
        let blade = along(stands - std::f32::consts::FRAC_PI_2);
        let side = haft.cross(blade);
        let held = middle + along(hands) * OUT;
        let turned = Quat::from_mat3(&Mat3::from_cols(-blade, -side, haft));
        let other = Quat::from_mat3(&Mat3::from_cols(blade, -side, -haft));
        let low = held - haft * BELOW;
        let bent = [
            (r, held - turned * GRIP, turned, right),
            (l, low + other * GRIP, other, -right),
        ];
        let mut set = places.p1();
        for ((arm, wanted, hand, out), bones) in bent.into_iter().zip(gripped.arms) {
            let Some(turns) = reach(&arm, wanted, hand, out * 0.8 - Vec3::Y) else {
                continue;
            };
            for (bone, turn) in bones.into_iter().skip(1).zip(turns) {
                if let Ok(mut place) = set.get_mut(bone) {
                    place.rotation = place.rotation.slerp(turn, weight);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pick_goes_up_comes_down_hard_and_lands_when_it_is_said_to() {
        assert!(height(0.0) < 0.01);
        assert!(height(SWING * (LANDS - 0.16)) > 0.99);
        assert!(height(SWING * LANDS) < 0.05);
        assert!(height(SWING) < 0.05);
    }

    #[test]
    fn an_arm_reaches_what_it_is_sent_to() {
        let at = |x: f32, y: f32| GlobalTransform::from_xyz(x, y, 0.0);
        let arm = [at(0.0, 1.4), at(0.2, 1.4), at(0.2, 1.1), at(0.2, 0.83)];
        let wanted = Vec3::new(0.1, 1.5, -0.4);
        let hand = Quat::from_rotation_y(0.7);
        let [upper, lower, held] = reach(&arm, wanted, hand, Vec3::X - Vec3::Y).unwrap();
        let elbow = arm[1].translation() + upper * Vec3::new(0.0, -0.3, 0.0);
        let wrist = elbow + upper * lower * Vec3::new(0.0, -0.27, 0.0);
        assert!(wrist.distance(wanted) < 1e-3, "{wrist}");
        assert!((upper * lower * held).angle_between(hand) < 1e-3);
    }

    #[test]
    fn the_hands_hold_one_haft() {
        let haft = Vec3::Z;
        assert!((in_hand() * Vec3::Y).distance(haft) < 1e-5);
        assert!((in_hand() * Vec3::Z).distance(Vec3::NEG_X) < 1e-5);
    }
}
