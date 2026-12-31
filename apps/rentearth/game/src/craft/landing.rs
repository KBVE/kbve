//! Where the flown starship would set down, shown before it does: a
//! placement preview on the ground under it, a glass ghost of the ship as it
//! would stand landed (gear down, ramp out) over its footprint, green where
//! it may land and red where it may not (the ground too steep under it, the
//! sea, or something standing in its way: a tree, a boulder, a building),
//! and L brings it down only on green.

use avian3d::prelude::{ColliderOf, SpatialQuery, SpatialQueryFilter};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;

use crate::craft::launch::Rig;
use crate::craft::ship::{Parked, Ship};
use crate::craft::starship::{Starship, laid_out};
use crate::places::solid::Layer;

/// Degrees the ship leans to stand its three feet on sloping ground, metres
/// each leg reaches past its rest for what the lean leaves (its foot slides
/// out and two rings let down out of its strut), metres over the soles that
/// what is in the hull's way stands, and metres the ground is kept off it.
const LEAN: f32 = 8.0;
pub const REACH: f32 = 2.6;
const BELLY: f32 = 2.0;
const SPARE: f32 = 0.2;
/// Metres over the land to which what stands on it is in the way, rather than
/// a deck over it.
const LUMP: f32 = 60.0;
/// Metres over the belly that must be clear of anything solid.
const CLEAR: f32 = 10.0;
/// Samples across the footprint, each way.
const ACROSS: i32 = 5;
const ALONG: i32 = 9;
/// Of the footprint's half-size, how far between a sample and the next lies
/// each one's own.
pub const APART: Vec2 = Vec2::new(1.0 / (ACROSS - 1) as f32, 1.0 / (ALONG - 1) as f32);
/// Metres past the footprint's corners those on foot keep out of.
const KEEP_OUT: f32 = 3.0;
/// Clearance under which the preview is shown: the height L lands from.
const SHOWN_UNDER: f32 = crate::craft::launch::LAND_FROM;
/// Pieces smaller than this across are left out of the ghost: its shell and
/// gear read, not the cups in its galley.
const GHOST_LEAST: f32 = 1.5;

pub struct LandingPlugin;

impl Plugin for LandingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LandingSpot>().add_systems(
            Update,
            (fit, judge, glaze)
                .chain()
                .in_set(crate::base::Phase::React),
        );
    }
}

/// Why the ship may not land where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Misfit {
    Steep,
    Sea,
    Blocked,
}

impl Misfit {
    pub fn words(self) -> &'static str {
        match self {
            Misfit::Steep => "Too steep to land",
            Misfit::Sea => "Can't land on water",
            Misfit::Blocked => "Something's in the way",
        }
    }
}

/// Where the flown ship would come down, and whether it may: its ground's
/// top, and what is wrong there, if anything. None while it is not in reach
/// of the ground.
#[derive(Resource, Default, Debug)]
pub struct LandingSpot {
    pub ground: Option<f32>,
    pub misfit: Option<Misfit>,
    pub footing: Option<Footing>,
    pub clearing: Option<Clearing>,
}

/// The ground a landing ship comes down on, which those on foot clear: its
/// middle and how far out from it.
#[derive(Clone, Copy, Debug)]
pub struct Clearing {
    pub at: Vec2,
    pub reach: f32,
}

impl LandingSpot {
    pub fn fits(&self) -> bool {
        self.ground.is_some() && self.misfit.is_none()
    }
}

/// A preview's glass. It adds its glow: thicker where more of what it is
/// lies behind, brightest along its edges, as a hologram's is.
pub(crate) fn glass(r: f32, g: f32, b: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba(r, g, b, 0.15),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        double_sided: true,
        cull_mode: None,
        ..default()
    }
}

/// On the preview: the ghost ship and its footprint under one root, stood
/// where it would land in the hull's frame; the two looks of each, fitting
/// and not.
#[derive(Component)]
pub struct PlacementPreview {
    fits: Handle<StandardMaterial>,
    misfits: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    red_glass: Handle<StandardMaterial>,
    footprint: Entity,
}

/// On a mesh of the ghost ship, its own material put aside for the glass.
#[derive(Component)]
struct Glazed;

/// How the ship stands on its three feet: leant by `lean` about `pivot`
/// from level, raised `rise`, and how far each foot reaches down past its
/// rest to the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Footing {
    pub lean: Quat,
    pub pivot: Vec3,
    pub rise: f32,
    pub reach: Vec<f32>,
}

impl Footing {
    /// A transform of the ship, or of any part of it, as it stood level, as
    /// it stands on its feet.
    pub fn stand(&self, level: Transform) -> Transform {
        let mut stood = level;
        stood.rotate_around(self.pivot, self.lean);
        stood.translation.y += self.rise;
        stood
    }

    pub fn point(&self, level: Vec3) -> Vec3 {
        self.pivot + self.lean * (level - self.pivot) + Vec3::Y * self.rise
    }
}

/// The ship's footing with its feet, stood level, at `feet` over ground at
/// `grounds`: leant to the ground's plane up to [`LEAN`], each leg reaching
/// the rest up to [`REACH`]; none where they cannot.
pub fn footing(feet: &[Vec3], grounds: &[f32]) -> Option<Footing> {
    let ground: Vec<Vec3> = feet
        .iter()
        .zip(grounds)
        .map(|(f, g)| f.with_y(*g))
        .collect();
    let [a, b, c] = ground[..] else {
        return None;
    };
    let pivot = (a + b + c) / 3.0;
    let up = (b - a).cross(c - a).normalize_or(Vec3::Y);
    let up = if up.y < 0.0 { -up } else { up };
    let full = Quat::from_rotation_arc(Vec3::Y, up);
    let share = (LEAN.to_radians() / full.angle_between(Quat::IDENTITY).max(1e-6)).min(1.0);
    let lean = Quat::IDENTITY.slerp(full, share);
    let stood: Vec<f32> = feet
        .iter()
        .map(|f| (pivot + lean * (*f - pivot)).y)
        .collect();
    let rise = grounds
        .iter()
        .zip(&stood)
        .map(|(g, y)| g - y)
        .fold(f32::MIN, f32::max);
    let reach: Vec<f32> = grounds
        .iter()
        .zip(&stood)
        .map(|(g, y)| y + rise - g)
        .collect();
    reach.iter().all(|r| *r <= REACH + 1e-3).then_some(Footing {
        lean,
        pivot,
        rise,
        reach,
    })
}

/// The footprint's samples, from its middle to its edges at one.
pub fn spots() -> impl Iterator<Item = Vec2> {
    let across = |i: i32, n: i32| i as f32 / (n - 1) as f32 * 2.0 - 1.0;
    (0..ACROSS)
        .flat_map(move |i| (0..ALONG).map(move |k| Vec2::new(across(i, ACROSS), across(k, ALONG))))
}

/// What is wrong with landing on ground whose tops under the footprint are
/// `tops`, each standing `over` the soles as stood there and the hull
/// standing `under` over them, with the sea at `sea`, `blocked` or not.
fn misfit(tops: &[f32], over: &[f32], under: &[f32], sea: f32, blocked: bool) -> Option<Misfit> {
    if tops.iter().any(|y| *y <= sea) {
        return Some(Misfit::Sea);
    }
    if over.iter().zip(under).any(|(h, hull)| *h > hull - SPARE) {
        return Some(Misfit::Steep);
    }
    blocked.then_some(Misfit::Blocked)
}

fn fit(
    mut commands: Commands,
    rig: Option<Res<Rig>>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut done: Local<bool>,
) {
    let (false, Some(_), Some(shape), Some(scene)) =
        (*done, rig, laid_out(), crate::craft::starship::scene())
    else {
        return;
    };
    *done = true;
    let footing = |r: f32, g: f32, b: f32| StandardMaterial {
        base_color: Color::srgba(r, g, b, 0.16),
        emissive: LinearRgba::rgb(r, g, b) * 2.0,
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    let fits = materials.add(footing(0.25, 1.0, 0.45));
    let root = commands
        .spawn((
            Name::new("landing preview"),
            // Not home's, to be put away on another planet.
            crate::world::anchor::Unmoored,
            Transform::default(),
            Visibility::Hidden,
        ))
        .id();
    let footprint = commands
        .spawn((
            Mesh3d(meshes.add(Plane3d::new(Vec3::Y, shape.half))),
            MeshMaterial3d(fits.clone()),
            Transform::from_translation(Vec3::new(
                shape.middle.x,
                shape.sole + 0.08,
                shape.middle.y,
            )),
            NotShadowCaster,
            NotShadowReceiver,
            ChildOf(root),
        ))
        .id();
    commands.entity(root).insert(PlacementPreview {
        fits,
        misfits: materials.add(footing(1.0, 0.25, 0.2)),
        glass: materials.add(glass(0.3, 1.0, 0.55)),
        red_glass: materials.add(glass(1.0, 0.3, 0.25)),
        footprint,
    });
    // The ship again, each piece at its coarsest, as it stands landed.
    let mut ghosted = 0;
    for placement in &scene.placements {
        let Some(piece) = scene.pieces.get(&placement.piece) else {
            continue;
        };
        let across = piece.reach * placement.at.scale.abs().max_element();
        if !placement.visible || across < GHOST_LEAST {
            continue;
        }
        let gltf = piece.lods.last().map_or(&piece.gltf, |lod| &lod.gltf);
        commands.spawn((
            WorldAssetRoot(
                assets
                    .load(GltfAssetLabel::Scene(0).from_asset(format!("{}/{gltf}", scene.folder))),
            ),
            placement.at,
            ChildOf(root),
        ));
        ghosted += 1;
    }
    info!("landing: a ghost of {ghosted} pieces");
}

/// Under the flown ship near the ground: where its feet would come down,
/// level with its heading, and whether it may.
/// Metres and radians a ship moves or turns before its landing is judged
/// again.
const JUDGED_MOVED: f32 = 0.2;
const JUDGED_TURNED: f32 = 0.005;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn judge(
    rig: Option<Res<Rig>>,
    mut spot: ResMut<LandingSpot>,
    spatial: SpatialQuery,
    bodies: Query<&ColliderOf>,
    ships: Query<(&Transform, &Ship), (With<Starship>, Without<Parked>)>,
    hulls: Query<&Transform, (Without<Starship>, Without<PlacementPreview>)>,
    mut ghost: Query<(&PlacementPreview, &mut Transform, &mut Visibility), Without<Starship>>,
    mut footprints: Query<&mut MeshMaterial3d<StandardMaterial>, Without<Glazed>>,
    mut judged: Local<Option<(Vec3, f32)>>,
) {
    let mut ghost = ghost.single_mut().ok();
    let near = rig.as_ref().and_then(|rig| {
        let (at, ship) = ships.get(rig.root).ok()?;
        (ship.clearance() <= SHOWN_UNDER).then_some((rig, at, ship))
    });
    let (Some((rig, at, ship)), Some(shape), Ok(hull)) = (
        near,
        laid_out(),
        rig.as_ref()
            .map_or(Err(()), |r| hulls.get(r.hull).map_err(|_| ())),
    ) else {
        if judged.take().is_some() {
            *spot = LandingSpot::default();
        }
        if let Some((_, _, seen)) = &mut ghost {
            seen.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    // Judged again only once the ship has moved or turned enough to land
    // elsewhere: 45 rays a frame into the city otherwise.
    let still = judged.is_some_and(|(was, heading)| {
        was.distance(at.translation) < JUDGED_MOVED
            && (heading - ship.heading).abs() < JUDGED_TURNED
    });
    if still {
        return;
    }
    *judged = Some((at.translation, ship.heading));
    let ours = |e: Entity| bodies.get(e).is_ok_and(|of| of.body == rig.root);
    let props = SpatialQueryFilter::from_mask(Layer::Prop);
    // The ship as it would stand: level, turned as it flies.
    let level = Transform {
        rotation: Quat::from_rotation_y(ship.heading),
        ..*at
    };
    let laid = level.mul_transform(*hull);
    let local = |x: f32, z: f32| {
        laid.transform_point(Vec3::new(
            shape.middle.x + x * shape.half.x,
            shape.sole,
            shape.middle.y + z * shape.half.y,
        ))
    };
    let top = |point: Vec3| {
        let from = Vec3::new(point.x, at.translation.y + 2.0, point.z);
        spatial
            .cast_ray_predicate(from, Dir3::NEG_Y, 4000.0, true, &props, &|e| !ours(e))
            .map(|hit| from.y - hit.distance)
            .unwrap_or_else(|| crate::world::terrain::height(point.x, point.z))
    };
    let samples: Vec<Vec3> = spots().map(|spot| local(spot.x, spot.y)).collect();
    let tops: Vec<f32> = samples.iter().map(|s| top(*s)).collect();
    let high = tops.iter().copied().fold(f32::MIN, f32::max);
    let feet: Vec<Vec3> = shape
        .feet
        .iter()
        .map(|f| laid.transform_point(Vec3::new(f.x, shape.sole, f.y)))
        .collect();
    let grounds: Vec<f32> = feet.iter().map(|f| top(*f)).collect();
    let stood = footing(&feet, &grounds);
    let sole = local(0.0, 0.0);
    let land = |at: &Vec3| crate::world::terrain::height(at.x, at.z);
    let cluttered = |at: &[Vec3], tops: &[f32]| {
        (at.iter().zip(tops)).any(|(at, top)| (0.5..LUMP).contains(&(top - land(at))))
    };
    let wrong = match &stood {
        None if cluttered(&feet, &grounds) => Some(Misfit::Blocked),
        None => Some(Misfit::Steep),
        Some(stood) => {
            let over: Vec<f32> = samples
                .iter()
                .zip(&tops)
                .map(|(s, top)| top - stood.point(*s).y)
                .collect();
            // Anything solid but the ship over its belly, up to its height.
            let upright = stood.lean * laid.rotation;
            let blocked = spatial
                .shape_intersections(
                    &avian3d::prelude::Collider::cuboid(
                        shape.half.x * 2.0 * 0.95,
                        CLEAR,
                        shape.half.y * 2.0 * 0.95,
                    ),
                    stood.point(sole) + upright * Vec3::Y * (BELLY + CLEAR * 0.5),
                    upright,
                    &props,
                )
                .into_iter()
                .any(|e| !ours(e));
            misfit(
                &tops,
                &over,
                &shape.under,
                crate::world::terrain::waterline(),
                blocked,
            )
            .map(|wrong| match wrong {
                Misfit::Steep if cluttered(&samples, &tops) => Misfit::Blocked,
                wrong => wrong,
            })
        }
    };
    *spot = LandingSpot {
        ground: Some(high),
        misfit: wrong,
        footing: stood.clone(),
        clearing: Some(Clearing {
            at: sole.xz(),
            reach: shape.half.length() + KEEP_OUT,
        }),
    };
    let Some((preview, placed, seen)) = &mut ghost else {
        return;
    };
    // Where its feet cannot stand there is nothing to show.
    seen.set_if_neq(match &stood {
        Some(_) => Visibility::Inherited,
        None => Visibility::Hidden,
    });
    if let Some(stood) = &stood {
        **placed = stood.stand(laid);
    }
    let wanted = match wrong {
        None => &preview.fits,
        Some(_) => &preview.misfits,
    };
    if let Ok(mut look) = footprints.get_mut(preview.footprint)
        && look.0 != *wanted
    {
        look.0 = wanted.clone();
    }
}

/// The ghost's meshes, as they come in, given its glass, green or red as the
/// spot is, and no shadow.
#[allow(clippy::type_complexity)]
fn glaze(
    mut commands: Commands,
    preview: Query<(Entity, &PlacementPreview)>,
    spot: Res<LandingSpot>,
    fresh: Query<(Entity, &ChildOf), (Added<MeshMaterial3d<StandardMaterial>>, Without<Glazed>)>,
    parents: Query<&ChildOf>,
    mut glazed: Query<&mut MeshMaterial3d<StandardMaterial>, With<Glazed>>,
) {
    let Ok((root, preview)) = preview.single() else {
        return;
    };
    let wanted = match spot.misfit {
        None => &preview.glass,
        Some(_) => &preview.red_glass,
    };
    for (mesh, parent) in &fresh {
        if mesh == preview.footprint {
            continue;
        }
        let mut at = parent.parent();
        let ours = loop {
            if at == root {
                break true;
            }
            match parents.get(at) {
                Ok(up) => at = up.parent(),
                Err(_) => break false,
            }
        };
        if ours {
            commands.entity(mesh).insert((
                Glazed,
                MeshMaterial3d(wanted.clone()),
                NotShadowCaster,
                NotShadowReceiver,
            ));
        }
    }
    for mut look in &mut glazed {
        if look.0 != *wanted {
            look.0 = wanted.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level ground, clear, is landed on; the sea, ground up against the
    /// hull, or something in the way is not, the sea first.
    #[test]
    fn a_spot_is_landed_on_only_dry_clear_and_under_the_hull() {
        let hull = [2.4, 2.4, f32::INFINITY];
        let tops = [10.0, 10.3, 9.8];
        let on = |over: &[f32; 3], blocked: bool| misfit(&tops, over, &hull, 0.0, blocked);
        assert_eq!(on(&[0.0, 0.3, -0.2], false), None);
        assert_eq!(on(&[0.0, 2.3, 0.0], false), Some(Misfit::Steep));
        assert_eq!(on(&[0.0, 0.0, 6.0], false), None, "a bank beside the hull");
        assert_eq!(on(&[0.0; 3], true), Some(Misfit::Blocked));
        assert_eq!(
            misfit(&[-1.0, 2.0], &[0.0; 2], &hull, 0.0, true),
            Some(Misfit::Sea)
        );
        use crate::world::terrain::land::{OCHRE, STARTER};
        let low = [-80.0, -80.2];
        let on = |land: crate::world::terrain::land::Land| {
            misfit(&low, &[0.0; 2], &hull, land.waterline(), false)
        };
        assert_eq!(on(STARTER), Some(Misfit::Sea));
        assert_eq!(on(OCHRE), None, "a dry world's low ground");
    }

    fn feet() -> Vec<Vec3> {
        [(5.0, 21.0), (12.0, -7.4), (-2.0, -7.4)]
            .map(|(x, z)| Vec3::new(x, 50.0, z))
            .to_vec()
    }

    /// On a gentle slope it leans to it, every foot on the ground; on one
    /// past its lean, the legs take up what is left; past both, it does not
    /// land.
    #[test]
    fn three_feet_stand_on_a_slope_within_the_lean_and_the_legs_reach() {
        let slope = |rise: f32| {
            let grounds: Vec<f32> = feet().iter().map(|f| 10.0 + f.z * rise).collect();
            (footing(&feet(), &grounds), grounds)
        };
        for rise in [0.0, 0.05, -0.08] {
            let (stood, grounds) = slope(rise);
            let stood = stood.unwrap();
            for ((f, g), r) in feet().iter().zip(&grounds).zip(&stood.reach) {
                let down = stood.point(*f).y - r;
                assert!((down - g).abs() < 0.1, "{rise}: a foot at {down} over {g}");
                assert!(*r < 0.1, "{rise}: leant, no leg reaches: {r}");
            }
        }
        let (stood, grounds) = slope(0.16);
        let stood = stood.expect("a little past the lean, the legs reach");
        assert!(stood.reach.iter().any(|r| *r > 0.1), "{stood:?}");
        for ((f, g), r) in feet().iter().zip(&grounds).zip(&stood.reach) {
            assert!((stood.point(*f).y - r - g).abs() < 0.1);
        }
        assert_eq!(slope(0.3).0, None);
    }
}
