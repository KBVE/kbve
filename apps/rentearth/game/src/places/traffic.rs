//! Cirrus's flying traffic: cars and freighters of the pack's, streaming round
//! the towers in lanes. They are for the eye alone, with nothing to run into.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::lamps::{Bulb, BulbMaterial, bulbs};
use crate::actors::camera::Eye;

pub struct TrafficPlugin;

impl Plugin for TrafficPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, launch).add_systems(
            Update,
            (near, fly.run_if(crowded))
                .chain()
                .run_if(crate::base::state::world_runs),
        );
    }
}

/// A closed way through the air, in the city's frame.
struct Lane {
    points: &'static [[f32; 3]],
    /// The files it is flown in: metres right of its middle, over it, and
    /// which way along it.
    rows: &'static [[f32; 3]],
    /// Metres a second, and between one craft and the next.
    speed: f32,
    gap: f32,
}

const AVENUE: &[[f32; 3]] = &[[-8.0, 0.0, 1.0], [8.0, 6.0, -1.0]];
const HIGHWAY: &[[f32; 3]] = &[[-10.0, 0.0, 1.0], [10.0, 7.0, -1.0]];

const LANES: &[Lane] = &[
    // Round the near slab and over the streets.
    Lane {
        points: &[
            [535.0, 140.0, 70.0],
            [545.0, 145.0, -110.0],
            [535.0, 160.0, -250.0],
            [330.0, 178.0, -270.0],
            [170.0, 190.0, -245.0],
            [150.0, 195.0, -110.0],
            [160.0, 172.0, 40.0],
            [330.0, 140.0, 55.0],
        ],
        rows: AVENUE,
        speed: 24.0,
        gap: 62.0,
    },
    // Round the far slab.
    Lane {
        points: &[
            [560.0, 185.0, 90.0],
            [760.0, 190.0, 70.0],
            [930.0, 185.0, -20.0],
            [950.0, 180.0, -160.0],
            [800.0, 185.0, -260.0],
            [600.0, 190.0, -250.0],
            [535.0, 185.0, -110.0],
        ],
        rows: AVENUE,
        speed: 26.0,
        gap: 60.0,
    },
    // Round the Spire.
    Lane {
        points: &[
            [362.0, 230.0, -370.0],
            [160.0, 225.0, -440.0],
            [80.0, 235.0, -661.0],
            [160.0, 240.0, -870.0],
            [362.0, 250.0, -960.0],
            [570.0, 240.0, -870.0],
            [660.0, 235.0, -661.0],
            [570.0, 225.0, -440.0],
        ],
        rows: AVENUE,
        speed: 30.0,
        gap: 66.0,
    },
    // Past the Grand Deck and round the near drum.
    Lane {
        points: &[
            [-420.0, 85.0, 260.0],
            [-150.0, 62.0, 215.0],
            [80.0, 55.0, 190.0],
            [300.0, 70.0, 210.0],
            [560.0, 95.0, 230.0],
            [770.0, 120.0, 420.0],
            [760.0, 140.0, 700.0],
            [460.0, 150.0, 830.0],
            [150.0, 140.0, 700.0],
            [-100.0, 115.0, 480.0],
            [-380.0, 100.0, 420.0],
        ],
        rows: AVENUE,
        speed: 32.0,
        gap: 64.0,
    },
    // Round the whole city.
    Lane {
        points: &[
            [-380.0, 170.0, -300.0],
            [-330.0, 165.0, -700.0],
            [-30.0, 175.0, -950.0],
            [40.0, 180.0, -640.0],
            [140.0, 178.0, -560.0],
            [260.0, 172.0, -330.0],
            [560.0, 170.0, -300.0],
            [900.0, 175.0, -420.0],
            [1160.0, 185.0, -560.0],
            [1400.0, 195.0, -420.0],
            [1450.0, 205.0, -50.0],
            [1500.0, 200.0, 400.0],
            [1300.0, 190.0, 820.0],
            [960.0, 185.0, 760.0],
            [830.0, 180.0, 420.0],
            [830.0, 172.0, 60.0],
            [400.0, 165.0, 30.0],
            [60.0, 160.0, 220.0],
            [-250.0, 165.0, 120.0],
        ],
        rows: HIGHWAY,
        speed: 44.0,
        gap: 74.0,
    },
    // In from the open sky past the decks, and out again.
    Lane {
        points: &[
            [-900.0, 330.0, 900.0],
            [-200.0, 150.0, 330.0],
            [250.0, 118.0, 120.0],
            [560.0, 128.0, 120.0],
            [1000.0, 260.0, 200.0],
            [1700.0, 420.0, -300.0],
            [1500.0, 520.0, -1300.0],
            [300.0, 480.0, -1500.0],
            [-900.0, 430.0, -700.0],
        ],
        rows: AVENUE,
        speed: 58.0,
        gap: 190.0,
    },
];

/// Metres between the places a way is kept at.
const STEP: f32 = 8.0;
/// Metres ahead a craft steers for, and how far past it the bend it banks
/// into is read.
const AHEAD: f32 = 12.0;
const BEND: f32 = 30.0;
const BANK: f32 = 1.1;
/// Nearer than this a craft is drawn finer.
const FINE: f32 = 130.0;
/// Further from the city than this, none is flown or drawn.
const SEEN: f32 = 9_000.0;

/// A craft flown: its piece, its levels near and far, how often it is seen,
/// and its nose, tail and half its breadth, metres.
struct Model {
    piece: &'static str,
    often: u32,
    nose: f32,
    tail: f32,
    half: f32,
}

const MODELS: [Model; 5] = [
    Model {
        piece: "cars__sm_car_01",
        often: 4,
        nose: 4.8,
        tail: -4.9,
        half: 1.7,
    },
    Model {
        piece: "cars__sm_car_02",
        often: 3,
        nose: 4.9,
        tail: -8.9,
        half: 2.2,
    },
    Model {
        piece: "cars__sm_car_03",
        often: 3,
        nose: 4.9,
        tail: -8.9,
        half: 2.2,
    },
    Model {
        piece: "cars__sm_car_04",
        often: 3,
        nose: 8.9,
        tail: -8.9,
        half: 2.0,
    },
    Model {
        piece: "ship__sm_ship_flying",
        often: 1,
        nose: 13.0,
        tail: -10.3,
        half: 3.0,
    },
];

/// A lane worked out: places along it, a step apart, and how long it is.
struct Way {
    places: Vec<Vec3>,
    step: f32,
}

impl Way {
    fn of(points: &[[f32; 3]]) -> Self {
        const FINELY: usize = 64;
        let at = |i: usize| Vec3::from_array(points[i % points.len()]);
        let n = points.len();
        let mut dense: Vec<Vec3> = (0..n)
            .flat_map(|i| {
                let [a, b, c, d] = [at(i + n - 1), at(i), at(i + 1), at(i + 2)];
                (0..FINELY).map(move |k| {
                    let t = k as f32 / FINELY as f32;
                    0.5 * (2.0 * b
                        + (c - a) * t
                        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                        + (3.0 * b - a - 3.0 * c + d) * t * t * t)
                })
            })
            .collect();
        dense.push(dense[0]);
        let length: f32 = dense.windows(2).map(|w| w[0].distance(w[1])).sum();
        let count = (length / STEP).round().max(4.0) as usize;
        let step = length / count as f32;
        let mut places = Vec::with_capacity(count);
        let mut gone = 0.0;
        for w in dense.windows(2) {
            let leg = w[0].distance(w[1]);
            while places.len() < count && places.len() as f32 * step < gone + leg {
                let share = (places.len() as f32 * step - gone) / leg;
                places.push(w[0].lerp(w[1], share));
            }
            gone += leg;
        }
        Self { places, step }
    }

    fn length(&self) -> f32 {
        self.places.len() as f32 * self.step
    }

    fn at(&self, along: f32) -> Vec3 {
        let n = self.places.len();
        let steps = along.rem_euclid(self.length()) / self.step;
        let i = steps as usize % n;
        self.places[i].lerp(self.places[(i + 1) % n], steps.fract())
    }
}

#[derive(Resource)]
struct Lanes(Vec<Way>);

/// The frame the traffic flies in, the city's. No craft is under it: Bevy's
/// transform workers are slow over one deep tree that all moves.
#[derive(Component)]
struct Traffic;

/// A craft in a lane: where along it, and which file.
#[derive(Component)]
struct Craft {
    lane: usize,
    from: f32,
    row: Vec3,
    bob: f32,
}

impl Craft {
    fn pose(&self, way: &Way, speed: f32, now: f64) -> Transform {
        let run = (f64::from(speed) * now).rem_euclid(f64::from(way.length())) as f32;
        let facing = self.row.z;
        let along = self.from + run * facing;
        let at = way.at(along);
        let ahead = way.at(along + AHEAD * facing);
        let on = way.at(along + (AHEAD + BEND) * facing);
        let heading = (ahead - at).normalize_or(Vec3::X);
        let then = (on - ahead).normalize_or(heading);
        let lane = heading * facing;
        let right = lane.cross(Vec3::Y).normalize_or(Vec3::Z);
        let bob = (now * 0.9 + f64::from(self.bob)).sin() as f32 * 0.4;
        let place = at + right * self.row.x + Vec3::Y * (self.row.y + bob);
        let bend = heading.cross(then).y;
        let turn = Transform::IDENTITY.looking_to(heading, Vec3::Y).rotation
            * Quat::from_rotation_z((bend * BANK).clamp(-0.5, 0.5))
            * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        Transform::from_translation(place).with_rotation(turn)
    }
}

fn chance(n: u32) -> f32 {
    let n = (n ^ 0x5bd1_e995).wrapping_mul(0x2745_937f);
    let n = (n ^ (n >> 15)).wrapping_mul(0x85eb_ca6b);
    ((n ^ (n >> 13)) >> 8) as f32 / (1 << 24) as f32
}

fn picked(n: u32) -> usize {
    let all: u32 = MODELS.iter().map(|m| m.often).sum();
    let mut left = (chance(n) * all as f32) as u32;
    for (i, model) in MODELS.iter().enumerate() {
        if left < model.often {
            return i;
        }
        left -= model.often;
    }
    0
}

/// A craft's lights: white ahead, red behind, and a strobe under it.
fn lights(model: &Model) -> Vec<Bulb> {
    let lamp = |at: Vec3, face: Vec3, colour: Vec3, radius: f32| Bulb {
        at,
        face,
        colour,
        radius,
        blink: Bulb::ALWAYS,
    };
    let (white, red) = (Vec3::new(1.5, 1.7, 2.0), Vec3::new(2.4, 0.12, 0.08));
    [-1.0, 1.0]
        .into_iter()
        .flat_map(|side| {
            let z = side * model.half;
            [
                lamp(Vec3::new(model.nose, 0.9, z), Vec3::X, white, 2.2),
                lamp(Vec3::new(model.tail, 1.1, z), Vec3::NEG_X, red, 2.0),
            ]
        })
        .collect()
}

fn launch(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BulbMaterial>>,
) {
    let Some(data) = crate::places::scene::data() else {
        return;
    };
    let models: Vec<_> = MODELS
        .iter()
        .filter_map(|model| {
            let piece = data.pieces.get(model.piece)?;
            let file = |n: usize| {
                let gltf = piece.lods.get(n).map_or(&piece.gltf, |lod| &lod.gltf);
                assets.load::<Mesh>(format!("{}/{gltf}#Mesh0/Primitive0", data.folder))
            };
            let material: Handle<StandardMaterial> =
                assets.load(format!("{}/{}#Material0/std", data.folder, piece.gltf));
            Some((
                file(0),
                file(2),
                material,
                meshes.add(bulbs(&lights(model))),
            ))
        })
        .collect();
    if models.len() != MODELS.len() {
        return;
    }
    let lit = materials.add(BulbMaterial::default());
    let frame = crate::places::scene::city_frame();
    commands.spawn((Name::new("traffic"), Traffic, frame, Visibility::default()));
    let ways: Vec<Way> = LANES.iter().map(|lane| Way::of(lane.points)).collect();
    let mut count = 0u32;
    for (index, (lane, way)) in LANES.iter().zip(&ways).enumerate() {
        for row in lane.rows {
            let many = (way.length() / lane.gap) as u32;
            let gap = way.length() / many as f32;
            for n in 0..many {
                count += 1;
                // A file has its gaps.
                if chance(count * 7 + 3) < 0.15 {
                    continue;
                }
                let craft = Craft {
                    lane: index,
                    from: (n as f32 + chance(count) * 0.55) * gap,
                    row: Vec3::from_array(*row),
                    bob: chance(count + 9_000) * std::f32::consts::TAU,
                };
                let (near, far, material, lamps) = &models[picked(count + 4_000)];
                let at = frame * craft.pose(way, lane.speed, 0.0);
                let craft = commands.spawn((craft, at, Visibility::Inherited)).id();
                let ranges = [
                    (near, 0.0..0.0, FINE..FINE + 10.0),
                    (far, FINE..FINE + 10.0, SEEN..SEEN),
                ];
                for (mesh, start_margin, end_margin) in ranges {
                    commands.spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        bevy::camera::visibility::VisibilityRange {
                            start_margin,
                            end_margin,
                            use_aabb: false,
                        },
                        NotShadowCaster,
                        ChildOf(craft),
                    ));
                }
                commands.spawn((
                    Mesh3d(lamps.clone()),
                    MeshMaterial3d(lit.clone()),
                    NotShadowCaster,
                    ChildOf(craft),
                ));
            }
        }
    }
    info!("traffic: {count} places in {} lanes", ways.len());
    commands.insert_resource(Lanes(ways));
}

/// The traffic is there only while the city is near enough to see it.
#[allow(clippy::type_complexity)]
fn near(
    eye: Query<&GlobalTransform, With<Eye>>,
    mut traffic: Query<(&Transform, &mut Visibility), (With<Traffic>, Without<Craft>)>,
    mut crafts: Query<&mut Visibility, With<Craft>>,
) {
    let (Ok(eye), Ok((at, mut seen))) = (eye.single(), traffic.single_mut()) else {
        return;
    };
    let shown = match eye.translation().distance(at.translation) < SEEN {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
    };
    if seen.set_if_neq(shown) {
        for mut craft in &mut crafts {
            *craft = shown;
        }
    }
}

fn crowded(traffic: Query<&Visibility, With<Traffic>>) -> bool {
    traffic
        .single()
        .is_ok_and(|seen| *seen != Visibility::Hidden)
}

fn fly(
    time: Res<Time>,
    lanes: Option<Res<Lanes>>,
    frame: Query<&Transform, (With<Traffic>, Without<Craft>)>,
    mut crafts: Query<(&Craft, &mut Transform)>,
) {
    let (Some(lanes), Ok(frame)) = (lanes, frame.single()) else {
        return;
    };
    let now = time.elapsed_secs_f64();
    crafts.par_iter_mut().for_each(|(craft, mut at)| {
        *at = *frame * craft.pose(&lanes.0[craft.lane], LANES[craft.lane].speed, now);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_kept_at_even_steps_and_closes_on_itself() {
        for lane in LANES {
            let way = Way::of(lane.points);
            let n = way.places.len();
            for i in 0..n {
                let leg = way.places[i].distance(way.places[(i + 1) % n]);
                assert!((leg - way.step).abs() < way.step * 0.2, "{leg}");
            }
            let (end, start) = (way.at(way.length() - 0.01), way.at(0.0));
            assert!(end.distance(start) < 1.0);
        }
    }

    #[test]
    fn a_craft_noses_along_its_lane_the_way_its_file_runs() {
        let way = Way::of(LANES[0].points);
        for facing in [1.0, -1.0] {
            let craft = Craft {
                lane: 0,
                from: 40.0,
                row: Vec3::new(8.0, 0.0, facing),
                bob: 0.0,
            };
            let (at, then) = (craft.pose(&way, 20.0, 1.0), craft.pose(&way, 20.0, 1.2));
            let went = (then.translation - at.translation).normalize();
            assert!((at.rotation * Vec3::X).dot(went) > 0.9);
        }
    }

    /// No craft's file runs through what the city is solid with.
    #[test]
    fn no_lane_runs_through_the_city() {
        let Some(data) = crate::places::scene::data() else {
            return;
        };
        let Some(collision) = data.collision.as_ref() else {
            return;
        };
        let mut spots = Vec::new();
        for lane in LANES {
            let way = Way::of(lane.points);
            for row in lane.rows {
                let mut along = 0.0;
                while along < way.length() {
                    let craft = Craft {
                        lane: 0,
                        from: along,
                        row: Vec3::from_array(*row),
                        bob: 0.0,
                    };
                    spots.push(craft.pose(&way, 0.0, 0.0).translation);
                    along += 4.0;
                }
            }
        }
        use avian3d::prelude::SimpleCollider;
        for placement in &data.placements {
            if placement.role() != crate::places::scene::Role::City || !placement.collides {
                continue;
            }
            let Some(file) = collision.get(&placement.piece) else {
                continue;
            };
            let at = placement.at;
            for mut hull in file.hulls(at.scale.signum()) {
                hull.set_scale(at.scale.abs(), 10);
                let bounds = hull.aabb(at.translation, at.rotation, 0.0);
                for spot in &spots {
                    if spot.cmpge(bounds.min).all() && spot.cmple(bounds.max).all() {
                        assert!(
                            !hull.contains_point(at.translation, at.rotation, *spot),
                            "{} at {spot}",
                            placement.piece
                        );
                    }
                }
            }
        }
    }
}
