//! The few lights near the eye that throw shadows: a street lamp's pool or a
//! lent bulb, and the lamp or fill lighting the player most, is handed over
//! to a shadowed copy of itself, faded across so its shadow comes and goes
//! without a step.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::light::{PointLightShadowMap, RectLight};
use bevy::prelude::*;

use super::circuit::Level;
use super::glow::{GlowKey, Lending, in_sight};
use super::lamps::Pool;
use super::lend::{Hand, Wish};
use super::night::Night;
use super::scene::Balanced;
use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::world::sky::{Day, Roofed};

pub struct CastPlugin;

impl Plugin for CastPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PointLightShadowMap { size: SIZE })
            .init_resource::<Casting>()
            .add_systems(Startup, pool)
            .add_systems(PostUpdate, (sort_big, see_big))
            .add_systems(Startup, keys)
            .add_systems(
                Update,
                (
                    cast.after(super::glow::Lends).after(super::lamps::light),
                    key.before(super::city::dim).in_set(Keys),
                ),
            );
    }
}

/// Where the key lights are chosen and handed over.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Keys;

/// The layer big pieces are drawn on, which the eye and the sun see and the
/// shadowed copies do not: a slab or a tower crosses every face of a cube and
/// was drawn six times over for each.
const BIG: usize = 2;
/// Metres across a mesh over which it is left out of the copies' shadows.
const BIG_ACROSS: f32 = 24.0;

/// Shadowed lights at once, and the side of each face of their shadow cubes.
const CASTS: usize = 1;
const SIZE: usize = 512;
/// Metres under a lamp's pool its bulb is, where the shadowed copy hangs.
const BELOW: f32 = 0.4;
/// Metres round a copy left out of its shadows: a lamp's head, a bulb's piece.
const CLEAR_LAMP: f32 = 0.7;
const CLEAR_BULB: f32 = 0.3;
/// While the loading screen is up, one copy is lit this long in every so many
/// seconds, so the shadow pass's shaders are built behind it.
const WARM_ON: f32 = 0.1;
const WARM_EVERY: f32 = 1.5;
/// Seconds between choosing which sources cast.
const EVERY: f32 = 0.25;

/// Metres over the player's feet the light on them is weighed at.
const CHEST: f32 = 1.2;
/// The most lights on the player, strongest first, looked at for those it
/// reaches unblocked: lamps through a floor or a hull are passed over.
const LOOKED: usize = 12;
/// A spot's lumens for a rect's, as bright straight out from it: a rect
/// throws its lumens over pi, a spot over four pi.
const SPOT_FOR_RECT: f32 = 4.0;
/// The spot a rect is handed to: its edge, and where it begins to fall off,
/// as near as a cone comes to a flat emitter's cosine.
const SPOT_OUTER: f32 = 1.4;
const SPOT_INNER: f32 = 0.6;
const CLEAR_KEY: f32 = 0.3;
/// Lights handed to shadowed copies of themselves at once: the one lighting
/// the player most. Baked light and the occlusion pass carry the rest.
const KEYS: usize = 1;
/// Seconds a key's shadow takes to come or go.
const KEY_FADE: f32 = 1.5;
/// Where along a held-short range [`matched`] evens out: 0.75 keeps the ship's
/// hold within 5% of its lighting before.
const FLOOR_AT: f32 = 0.75;
/// How many times the sky a held light may fall to before it is let go.
const HOLD: f32 = 1.5;
/// Lux on the player below which a light's shadow would not be seen.
const FAINT_KEY: f32 = 50.0;
/// Metres toward the sun looked along for what shades the player from it.
const SHADED: f32 = 150.0;
/// Heights about the chest a light is looked for from: it is seen if any
/// one sees it.
const SIGHTS: [f32; 3] = [0.0, 0.5, -0.7];
/// The share of the way to a light left short of it, inside its fitting.
const HOUSED: f32 = 0.25;

/// What throws light near the eye.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Glow(GlowKey),
    Pool(Entity),
    /// A scene's lamp or a fill light, lighting the player.
    Key(Entity),
}

/// What a key's copy is: a spot for a rect, a point for a bulb.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Rect,
    Bulb,
}

#[derive(Clone, Copy)]
pub struct Shine {
    at: Vec3,
    colour: Color,
    range: f32,
    clear: f32,
}

/// Which sources cast, and how far on each shadowed copy is.
#[derive(Resource)]
pub struct Casting {
    hand: Hand<Source, Shine>,
    key: Hand<Entity, Shape>,
}

impl Default for Casting {
    fn default() -> Self {
        Self {
            hand: Hand::new(CASTS),
            key: Hand::fading(KEYS, KEY_FADE),
        }
    }
}

impl Casting {
    /// How much of a source's light its shadowed copy throws.
    pub fn taken(&self, source: Source) -> f32 {
        match source {
            Source::Key(entity) => self.key.weight(entity),
            source => self.hand.weight(source),
        }
    }
}

#[derive(Component)]
struct Cast;

/// On the key's shadowed copies, a spot and a point to each of [`KEYS`],
/// one of the two lit at a time.
#[derive(Component)]
struct Keyed(usize);

/// How far a light's shadowed copy reaches, where its own range is held
/// short so it does not light through what it would cast a shadow of.
#[derive(Component)]
pub struct Reach(pub f32);

fn pool(mut commands: Commands) {
    for _ in 0..CASTS {
        commands.spawn((
            Cast,
            RenderLayers::from_layers(&[0, crate::actors::people::baked::SHADES]),
            PointLight {
                intensity: 0.0,
                shadow_maps_enabled: true,
                contact_shadows_enabled: true,
                ..default()
            },
            Visibility::Hidden,
        ));
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn cast(
    time: Res<Time>,
    night: Res<Night>,
    lending: Res<Lending>,
    mut casting: ResMut<Casting>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut pools: Query<
        (
            Entity,
            &Pool,
            &GlobalTransform,
            &mut PointLight,
            &Visibility,
        ),
        Without<Cast>,
    >,
    mut casts: Query<(&mut PointLight, &mut Transform, &mut Visibility), With<Cast>>,
    loading: Query<(), With<super::city::Loading>>,
    (mut since, mut warm): (Local<f32>, Local<f32>),
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    if !loading.is_empty() {
        *warm += time.delta_secs();
        let lit = *warm % WARM_EVERY < WARM_ON;
        for (n, (mut light, mut placed, mut shown)) in casts.iter_mut().enumerate() {
            if n == 0 && lit {
                placed.translation = eye.translation();
                light.intensity = 0.0;
                light.range = 0.5;
                shown.set_if_neq(Visibility::Visible);
            } else {
                shown.set_if_neq(Visibility::Hidden);
            }
        }
        return;
    }
    *since += time.delta_secs();
    if *since >= EVERY {
        *since = 0.0;
        let by = eye.translation();
        let mut wishes = Vec::new();
        let mut wish = |source, at: Vec3, lumens: f32, colour, range: f32, clear: f32| {
            let far = at.distance(by);
            if lumens <= 0.0 || far > range {
                return;
            }
            wishes.push(Wish {
                key: source,
                value: Shine {
                    at,
                    colour,
                    range,
                    clear,
                },
                score: lumens / far.max(2.0).powi(2),
                seen: in_sight(eye, at, range),
                far,
            });
        };
        for (entity, pool, at, light, shown) in &pools {
            if *shown != Visibility::Hidden {
                wish(
                    Source::Pool(entity),
                    at.translation() - Vec3::Y * BELOW,
                    pool.0 * night.0,
                    light.color,
                    light.range,
                    CLEAR_LAMP,
                );
            }
        }
        for (key, glow, weight) in lending.bulbs.lights().flatten() {
            wish(
                Source::Glow(key),
                glow.at,
                glow.power * lending.lumens * weight,
                Color::linear_rgb(glow.colour.x, glow.colour.y, glow.colour.z),
                12.0,
                CLEAR_BULB,
            );
        }
        casting.hand.choose(&wishes);
    }
    casting.hand.step(time.delta_secs());

    for (entity, pool, _, mut light, _) in &mut pools {
        let lumens = pool.0 * night.0 * (1.0 - casting.taken(Source::Pool(entity)));
        if light.intensity != lumens {
            light.intensity = lumens;
        }
    }
    for ((mut light, mut placed, mut shown), lit) in casts.iter_mut().zip(casting.hand.lights()) {
        let Some((source, shine, weight)) = lit else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        let lumens = match source {
            Source::Pool(entity) => pools.get(entity).map_or(0.0, |(_, pool, ..)| pool.0) * night.0,
            Source::Glow(key) => lending
                .bulbs
                .lights()
                .flatten()
                .find(|(k, ..)| *k == key)
                .map_or(0.0, |(_, glow, lent)| glow.power * lending.lumens * lent),
            Source::Key(_) => 0.0,
        };
        placed.translation = shine.at;
        light.color = shine.colour;
        light.range = shine.range;
        light.shadow_map_near_z = shine.clear;
        light.intensity = lumens * weight;
        shown.set_if_neq(Visibility::Visible);
    }
}

fn keys(mut commands: Commands) {
    let layers = RenderLayers::from_layers(&[0, crate::actors::people::baked::SHADES]);
    for n in 0..KEYS {
        commands.spawn((
            Keyed(n),
            layers.clone(),
            SpotLight {
                intensity: 0.0,
                shadow_maps_enabled: true,
                contact_shadows_enabled: true,
                outer_angle: SPOT_OUTER,
                inner_angle: SPOT_INNER,
                shadow_map_near_z: CLEAR_KEY,
                ..default()
            },
            Visibility::Hidden,
        ));
        commands.spawn((
            Keyed(n),
            layers.clone(),
            PointLight {
                intensity: 0.0,
                shadow_maps_enabled: true,
                contact_shadows_enabled: true,
                shadow_map_near_z: CLEAR_KEY,
                ..default()
            },
            Visibility::Hidden,
        ));
    }
}

/// Bevy's falloff of a light to nothing at its `range`, without the square.
fn window(far: f32, range: f32) -> f32 {
    (1.0 - (far / range).powi(4)).clamp(0.0, 1.0).powi(2)
}

/// What a light gives at `far` metres of its `range`.
fn reaching(far: f32, range: f32) -> f32 {
    window(far, range) / far.max(1.0).powi(2)
}

/// The dimming of a copy let out from `range` to `reach`, to keep the floor
/// under it about as bright as its source left it.
fn matched(range: f32, reach: f32) -> f32 {
    if reach <= range {
        return 1.0;
    }
    let floor = range * FLOOR_AT;
    window(floor, range) / window(floor, reach)
}

/// The share a wired lamp gives now; whole for one on no circuit.
fn level_of(level: Option<&Level>) -> f32 {
    level.map_or(1.0, |level| level.0)
}

/// A light as its copy throws it: lumens, colour, how far and where.
struct Lit {
    lumens: f32,
    colour: Color,
    reach: f32,
    at: GlobalTransform,
}

/// A light's copy now, if it is shown, by what it is.
fn now(
    entity: Entity,
    rects: &Query<Rect>,
    bulbs: &Query<Bulb, BulbFilter>,
    fill: f32,
    share: f32,
) -> Option<Lit> {
    if let Ok((_, rect, balanced, reach, at, seen, level)) = rects.get(entity) {
        let reach = reach.map_or(rect.range, |reach| reach.0);
        return seen.get().then_some(Lit {
            lumens: balanced.0
                * share
                * level_of(level)
                * SPOT_FOR_RECT
                * matched(rect.range, reach),
            colour: rect.color,
            reach,
            at: *at,
        });
    }
    let (_, bulb, balanced, reach, at, seen, level) = bulbs.get(entity).ok()?;
    let reach = reach.map_or(bulb.range, |reach| reach.0);
    let lumens = balanced.map_or(fill, |balanced| balanced.0 * share * level_of(level));
    seen.get().then_some(Lit {
        lumens: lumens * matched(bulb.range, reach),
        colour: bulb.color,
        reach,
        at: *at,
    })
}

type Rect = (
    Entity,
    &'static RectLight,
    &'static Balanced,
    Option<&'static Reach>,
    &'static GlobalTransform,
    &'static InheritedVisibility,
    Option<&'static Level>,
);
type Bulb = (
    Entity,
    &'static PointLight,
    Option<&'static Balanced>,
    Option<&'static Reach>,
    &'static GlobalTransform,
    &'static InheritedVisibility,
    Option<&'static Level>,
);
type BulbFilter = (
    Or<(With<Balanced>, With<super::city::Fill>)>,
    Without<Keyed>,
    Without<Cast>,
);

/// The lights on the player most, of the scenes' lamps and the fill, where
/// the sun or moon is not more, each handed to a shadowed copy of itself.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn key(
    time: Res<Time>,
    day: Option<Res<Day>>,
    roofed: Res<Roofed>,
    spatial: SpatialQuery,
    mut casting: ResMut<Casting>,
    player: Query<&GlobalTransform, With<Player>>,
    sky: Query<(&DirectionalLight, &GlobalTransform)>,
    rects: Query<Rect>,
    bulbs: Query<Bulb, BulbFilter>,
    mut spots: Query<
        (&Keyed, &mut SpotLight, &mut Transform, &mut Visibility),
        Without<PointLight>,
    >,
    mut points: Query<
        (&Keyed, &mut PointLight, &mut Transform, &mut Visibility),
        Without<SpotLight>,
    >,
    loading: Query<(), With<super::city::Loading>>,
    (mut since, mut warm, mut lit, mut told): (
        Local<f32>,
        Local<f32>,
        Local<Vec<(f32, Entity, Shape, Vec3)>>,
        Local<String>,
    ),
    names: Query<&Name>,
) {
    let Some(day) = day else {
        return;
    };
    if !loading.is_empty() {
        *warm += time.delta_secs();
        let shown = match *warm % WARM_EVERY < WARM_ON {
            true => Visibility::Visible,
            false => Visibility::Hidden,
        };
        for (_, mut light, _, mut seen) in &mut spots {
            light.intensity = 0.0;
            seen.set_if_neq(shown);
        }
        return;
    }
    let fill = super::city::fill_lumens(&day);
    let share = super::city::lamp_share(&day, roofed.0);
    *since += time.delta_secs();
    if *since >= EVERY
        && let Ok(player) = player.single()
    {
        *since = 0.0;
        let chest = player.translation() + Vec3::Y * CHEST;
        let open = 1.0 - roofed.0;
        let props = SpatialQueryFilter::from_mask(super::solid::Layer::Prop);
        // In a hull's or a station's shade the sun is not what lights the
        // player, however bright it is overhead.
        let sunlit = |at: &GlobalTransform| {
            let Ok(way) = Dir3::new(at.back().as_vec3()) else {
                return true;
            };
            spatial.cast_ray(chest, way, SHADED, true, &props).is_none()
        };
        let sun = sky
            .iter()
            .filter(|(light, at)| light.shadow_maps_enabled && sunlit(at))
            .map(|(light, _)| light.illuminance * open)
            .fold(0.0, f32::max);
        let by_night = 1.0 - day.light();
        lit.clear();
        for (entity, rect, balanced, reach, at, seen, level) in &rects {
            let reach = reach.map_or(rect.range, |reach| reach.0);
            let off = chest - at.translation();
            let far = off.length();
            if !seen.get() || far >= reach {
                continue;
            }
            let facing = at.forward().dot(off / far.max(1e-3));
            if facing <= 0.05 {
                continue;
            }
            let lumens = balanced.0 * share * level_of(level) * matched(rect.range, reach);
            let lux = lumens / std::f32::consts::PI * facing * reaching(far, reach);
            lit.push((lux, entity, Shape::Rect, at.translation()));
        }
        for (entity, bulb, balanced, reach, at, seen, level) in &bulbs {
            let reach = reach.map_or(bulb.range, |reach| reach.0);
            let far = chest.distance(at.translation());
            if !seen.get() || far >= reach {
                continue;
            }
            let lumens = match balanced {
                Some(balanced) => balanced.0 * share * level_of(level),
                None => fill * by_night,
            } * matched(bulb.range, reach);
            let lux = lumens / (4.0 * std::f32::consts::PI) * reaching(far, reach);
            lit.push((lux, entity, Shape::Bulb, at.translation()));
        }
        lit.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut wishes = Vec::new();
        let mut unseen = Vec::new();
        let mut faint = Vec::new();
        let mut looked = 0;
        for &(lux, entity, shape, at) in lit.iter() {
            let held = if casting.key.weight(entity) > 0.0 {
                HOLD
            } else {
                1.0
            };
            if lux * held <= sun.max(FAINT_KEY) {
                faint.push((entity, lux));
                continue;
            }
            if held == 1.0 {
                if looked == LOOKED || wishes.len() > KEYS {
                    continue;
                }
                looked += 1;
            }
            let far = at.distance(chest);
            let seen = |from: Vec3| {
                let off = at - from;
                let Ok(way) = Dir3::new(off) else {
                    return false;
                };
                let short = (CLEAR_KEY * 2.0).max(off.length() * HOUSED);
                let reach = (off.length() - short).max(0.0);
                spatial.cast_ray(from, way, reach, true, &props).is_none()
            };
            // A held light is not let go for being hidden: its shadow says so.
            if held == 1.0 && !SIGHTS.iter().any(|&up| seen(chest + Vec3::Y * up)) {
                unseen.push((entity, lux));
                continue;
            }
            wishes.push(Wish {
                key: entity,
                value: shape,
                score: lux,
                seen: true,
                far,
            });
        }
        casting.key.choose(&wishes);
        let place = |entity: Entity| {
            let at = lit
                .iter()
                .find(|l| l.1 == entity)
                .map_or(Vec3::ZERO, |l| l.3);
            let name = names.get(entity).map_or("unnamed", |name| name.as_str());
            format!(
                "{name}@{:.0},{:.0},{:.0} {:.1}m",
                at.x,
                at.y,
                at.z,
                at.distance(chest)
            )
        };
        let who = |list: &mut dyn Iterator<Item = (Entity, f32)>| {
            list.map(|(e, lux)| (place(e), lux)).collect::<Vec<_>>()
        };
        let wanted = who(&mut wishes.iter().map(|w| (w.key, w.score)));
        let hidden = who(&mut unseen.iter().copied());
        let dim = who(&mut faint.iter().copied().take(4));
        let now = format!(
            "{:?} | {:?} | {:?}",
            wishes.iter().map(|w| w.key).collect::<Vec<_>>(),
            unseen.iter().map(|u| u.0).collect::<Vec<_>>(),
            faint.iter().take(4).map(|f| f.0).collect::<Vec<_>>()
        );
        if now != *told {
            let shown = |list: &[(String, f32)]| {
                list.iter()
                    .map(|(n, lux)| format!("{n} {lux:.0} lux"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            debug!(
                "key: wanted [{}], unseen [{}], faint [{}], sun {sun:.0} lux",
                shown(&wanted),
                shown(&hidden),
                shown(&dim)
            );
            *told = now;
        }
    }
    casting.key.step(time.delta_secs());

    let mut shining: [Option<(Shape, f32, Lit)>; KEYS] = Default::default();
    for (slot, held) in shining.iter_mut().zip(casting.key.lights()) {
        *slot = held.and_then(|(entity, shape, weight)| {
            now(entity, &rects, &bulbs, fill, share).map(|got| (shape, weight, got))
        });
    }
    for (Keyed(n), mut light, mut placed, mut shown) in &mut spots {
        match &shining[*n] {
            Some((Shape::Rect, weight, got)) => {
                let (_, turn, there) = got.at.to_scale_rotation_translation();
                placed.set_if_neq(Transform::from_translation(there).with_rotation(turn));
                let intensity = got.lumens * weight;
                if light.intensity != intensity
                    || light.color != got.colour
                    || light.range != got.reach
                {
                    light.intensity = intensity;
                    light.color = got.colour;
                    light.range = got.reach;
                }
                shown.set_if_neq(Visibility::Visible);
            }
            _ => {
                shown.set_if_neq(Visibility::Hidden);
            }
        }
    }
    for (Keyed(n), mut light, mut placed, mut shown) in &mut points {
        match &shining[*n] {
            Some((Shape::Bulb, weight, got)) => {
                placed.set_if_neq(Transform::from_translation(got.at.translation()));
                let intensity = got.lumens * weight;
                if light.intensity != intensity
                    || light.color != got.colour
                    || light.range != got.reach
                {
                    light.intensity = intensity;
                    light.color = got.colour;
                    light.range = got.reach;
                }
                shown.set_if_neq(Visibility::Visible);
            }
            _ => {
                shown.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// A mesh too big for a cube's faces moved to [`BIG`] alone.
#[allow(clippy::type_complexity)]
fn sort_big(
    mut commands: Commands,
    meshes: Query<
        (Entity, &Aabb, &GlobalTransform),
        (Added<Aabb>, With<Mesh3d>, Without<RenderLayers>),
    >,
) {
    for (entity, aabb, at) in &meshes {
        let across = Vec3::from(aabb.half_extents) * 2.0 * at.scale().abs();
        if across.max_element() > BIG_ACROSS {
            commands.entity(entity).try_insert(RenderLayers::layer(BIG));
        }
    }
}

/// The eye and the sun given [`BIG`] beside their own layers.
fn see_big(
    mut commands: Commands,
    eyes: Query<(Entity, Option<&RenderLayers>), With<Eye>>,
    suns: Query<(Entity, Option<&RenderLayers>), With<DirectionalLight>>,
) {
    for (entity, layers) in eyes.iter().chain(&suns) {
        let layers = layers.cloned().unwrap_or_default();
        if !layers.intersects(&RenderLayers::layer(BIG)) {
            commands.entity(entity).try_insert(layers.with(BIG));
        }
    }
}
