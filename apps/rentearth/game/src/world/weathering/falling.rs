//! What falls about the eye: rain and its splashes, snow, and a dry world's
//! blown dust. Each is one mesh of cards that the GPU places in a box round
//! the eye (`falling.wesl`), so none is moved here; what is worked out here
//! is how much of each falls, and how far the wind has carried it.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::math::DVec3;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::cover::{COVER, Cover};
use super::{Fallen, smooth};
use crate::actors::camera::{Eye, Followed};
use crate::places::lamps::Pool;
use crate::places::night::Night;
use crate::world::clouds::{Held, Weather};
use crate::world::planet::Globe;
use crate::world::sky::{Day, Roofed};
use crate::world::terrain::SEA;
use crate::world::wind::Wind;

pub struct FallingPlugin;

impl Plugin for FallingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Falls>::default())
            .init_resource::<Falling>()
            .add_systems(Startup, (compile, spawn))
            .add_systems(Update, fall)
            .add_systems(
                PostUpdate,
                (tell, show)
                    .chain()
                    .after(TransformSystems::Propagate)
                    .after(super::cover::look),
            );
    }
}

/// How hard each falls about the eye, 0 to 1, and how near a thunderstorm
/// is to being overhead.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub struct Falling {
    pub rain: f32,
    pub snow: f32,
    pub dust: f32,
    pub storm: f32,
    /// How closed over the sky is and lost the far view.
    pub murk: f32,
    /// And how thick the air with it, for the light.
    pub thick: f32,
}

impl Falling {
    pub fn any(&self) -> bool {
        self.rain.max(self.snow).max(self.dust) > LEAST
    }
}

/// Less than this falling is none.
const LEAST: f32 = 0.01;
/// Seconds rain takes to come on in full, and to stop.
const EASES: f32 = 60.0;
/// Of the rain in full, how much has the sky closed over.
const CLOSES: f32 = 0.7;
/// Metres up over which the murk thins to a third, as `sky::murk` has it, and
/// how far up it is thickened again to stand the same about the eye.
pub const THINS: f32 = 5_000.0;
const THICK_TO: f32 = 6_000.0;
/// Metres up over which the rain thins to none: over the highest decks.
const DRY_AT: [f32; 2] = [5_000.0, 7_000.0];
/// °C the air loses a metre up, as wet air does.
const LAPSE: f32 = 0.0045;
/// °C over which rain turns to snow.
const SNOWS: [f32; 2] = [1.5, -1.5];
/// Metres over the ground within which the snow lying on it has snow fall.
const OVER_SNOW: f32 = 600.0;
/// Dust in the air, of its calm, over which the wind is seen to blow it, and
/// the metres over the ground it blows up to.
const BLOWS: [f32; 2] = [1.6, 5.0];
const BLOWS_TO: f32 = 400.0;
/// Of a storm's, the dust that streams along the ground on a calm day.
const STREAMS: f32 = 0.22;

/// What falls at a place `up` over the sea under `weather`, as `wet` as it
/// has come to be, over ground
/// `ground` metres up of which `lying` is under snow, in air of `warmth` °C
/// at the sea's level.
fn falling(weather: &Weather, wet: f32, up: f32, ground: f32, lying: f32, warmth: f32) -> Falling {
    if weather.dust > 0.0 {
        let near = 1.0 - smooth(0.0, BLOWS_TO, up - ground);
        return Falling {
            dust: STREAMS.lerp(1.0, smooth(BLOWS[0], BLOWS[1], weather.dust)) * near,
            ..default()
        };
    }
    let wet = wet * (1.0 - smooth(DRY_AT[0], DRY_AT[1], up));
    let cold = 1.0 - smooth(SNOWS[1], SNOWS[0], warmth - up * LAPSE);
    let over = lying * (1.0 - smooth(OVER_SNOW * 0.5, OVER_SNOW, up - ground));
    let snow = cold.max(over);
    let thunder = smooth(0.8, 1.0, weather.kind) * smooth(0.8, 1.0, weather.dark);
    let murk = smooth(0.0, CLOSES, wet);
    let falls = match up < 0.0 && ground < 0.0 {
        true => 0.0,
        false => wet,
    };
    Falling {
        rain: falls * (1.0 - snow),
        snow: falls * snow,
        dust: 0.0,
        storm: falls * thunder,
        murk,
        thick: murk * (up.clamp(0.0, THICK_TO) / THINS).exp(),
    }
}

/// The ground under the eye, read now and then: how high it is and how much
/// of it lies under snow the year round.
#[derive(Default)]
pub(super) struct Ground {
    read: f32,
    height: f32,
    lying: f32,
}
const READ_EVERY: f32 = 0.5;

pub(super) fn fall(
    time: Res<Time>,
    held: Option<Res<Held>>,
    globe: Option<Res<Globe>>,
    space: Option<Res<crate::world::space::Space>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    (mut ground, mut came): (Local<Ground>, Local<Option<f32>>),
    mut now: ResMut<Falling>,
) {
    let (Some(held), Some(globe), Ok(eye)) = (held, globe, eye.single()) else {
        return;
    };
    if space.is_some_and(|space| space.at.is_some()) {
        now.set_if_neq(Falling::default());
        return;
    }
    let weather = held.weather_on(time.elapsed_secs(), globe.land.rain <= 0.0);
    let wet = match *came {
        Some(wet) => {
            let by = time.delta_secs() / EASES;
            super::toward(wet, weather.rain(), by, by)
        }
        None => weather.rain(),
    };
    *came = Some(wet);
    let dry = weather.dust <= 0.0 && wet <= 0.0;
    if dry {
        now.set_if_neq(Falling::default());
        return;
    }
    let at = eye.translation();
    ground.read -= time.delta_secs();
    if ground.read <= 0.0 {
        ground.read = READ_EVERY;
        let on = globe.plane(at);
        ground.height = crate::world::terrain::height_at(&globe, on);
        let [_, _, snow, ..] =
            crate::world::terrain::biome_at(&globe, on, ground.height, 1.0, -1_000.0);
        ground.lying = snow;
    }
    let way = DVec3::from_array(globe.way(at));
    let land = &globe.land;
    let warmth = land.equator - (land.equator - land.poles) * (way.y.abs() as f32).powi(3);
    let floor = match land.sea {
        true => ground.height.max(SEA),
        false => ground.height,
    };
    now.set_if_neq(falling(
        &weather,
        wet,
        at.y - SEA,
        floor - SEA,
        ground.lying,
        warmth,
    ));
}

/// What `falling.wesl` and `soak.wesl` read each frame.
pub const FALLING: Handle<ShaderBuffer> = uuid_handle!("3e7a90c4-18d5-4b6f-92ce-a50d7f41b8e3");
const SHADER: Handle<Shader> = uuid_handle!("c9b25f06-7e34-4ad1-8f90-61d3e8a4275b");
const SLOTS: usize = 14 + 2 * LAMPS;

/// Metres a side of the box everything falls in, which every place in it
/// repeats after: a whole share of the step the world is moved by.
const BOX: f32 = 32.0;

/// Metres a second rain and snow fall.
const RAIN_FALLS: f32 = 9.0;
const SNOW_FALLS: f32 = 1.3;
/// Of the wind at the ground, how much of it each is carried by.
const RAIN_BLOWN: f32 = 0.45;
const SNOW_BLOWN: f32 = 0.55;
/// And how many times it a dust storm's wind is.
const DUST_BLOWN: f32 = 2.6;

#[derive(Asset, AsBindGroup, TypePath, Clone)]
struct Falls {
    #[storage(0, read_only)]
    falling: Handle<ShaderBuffer>,
    #[storage(1, read_only)]
    cover: Handle<ShaderBuffer>,
}

impl Material for Falls {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// Drawn after the sea, which is blended too and would lie over it.
    fn depth_bias(&self) -> f32 {
        20_000.0
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(2),
        ])?];
        Ok(())
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("falling.wesl"),
            "rentearth/weathering/falling.wesl".to_owned(),
        ),
    );
}

/// What a card is, as `falling.wesl` has it, and how many of each there are.
const CARDS: [(f32, usize, Kind); 6] = [
    (0.0, 9_000, Kind::Rain),
    (1.0, 2_600, Kind::Rain),
    (2.0, 64, Kind::Rain),
    (3.0, 9_000, Kind::Snow),
    (4.0, 2_600, Kind::Dust),
    (5.0, 110, Kind::Dust),
];

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Rain,
    Snow,
    Dust,
}

/// One mesh of every card of `kind`: where in the box it starts, its
/// corner, and in its colour what it is and three chances of its own.
fn cards(kind: Kind) -> Mesh {
    let mut seed = 0x9e37_79b9_u32;
    let mut roll = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let (mut starts, mut corners, mut own, mut order) = (vec![], vec![], vec![], vec![]);
    for (what, count, _) in CARDS.iter().filter(|(.., of)| *of == kind) {
        for _ in 0..*count {
            let start = [roll(), roll(), roll()];
            let chances = [*what, roll(), roll(), roll()];
            let first = starts.len() as u32;
            for corner in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
                starts.push(start);
                corners.push(corner);
                own.push(chances);
            }
            order.extend([0, 1, 2, 0, 2, 3].map(|n| first + n));
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, starts)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, own)
    .with_inserted_indices(Indices::U32(order))
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Falls>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    crate::base::held::put_all(&mut buffers, &FALLING, &[Vec4::ZERO; SLOTS]);
    let material = materials.add(Falls {
        falling: FALLING,
        cover: COVER,
    });
    for kind in [Kind::Rain, Kind::Snow, Kind::Dust] {
        commands.spawn((
            kind,
            Mesh3d(meshes.add(cards(kind))),
            MeshMaterial3d(material.clone()),
            Visibility::Hidden,
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
}

fn show(falling: Res<Falling>, mut drawn: Query<(&Kind, &mut Visibility)>) {
    for (kind, mut seen) in &mut drawn {
        let much = match kind {
            Kind::Rain => falling.rain,
            Kind::Snow => falling.snow,
            Kind::Dust => falling.dust,
        };
        seen.set_if_neq(match much > LEAST {
            true => Visibility::Visible,
            false => Visibility::Hidden,
        });
    }
}

/// How far what falls has been carried, within [`BOX`], and where what the
/// eye follows was: its going slants the rain, the orbit's swing does not.
#[derive(Default)]
struct Carried {
    by: [Vec3; 5],
    was: Option<Vec3>,
    going: Vec3,
    lid: Vec2,
}

/// Metres a second past which the cover looked up about the eye trails it.
const OUTRUNS: f32 = 6.0;
/// Metres about the eye of one flying a ship under its roof, outrunning its
/// cover, in which nothing falls: the ship's inside.
const CABIN: f32 = 14.0;

fn cabin(flying: bool, under: f32, speed: f32) -> f32 {
    match flying {
        true => CABIN * smooth(0.3, 0.7, under) * smooth(OUTRUNS * 0.5, OUTRUNS, speed),
        false => 0.0,
    }
}

type Lit = (&'static GlobalTransform, &'static Pool, &'static PointLight);

#[allow(clippy::too_many_arguments)]
fn tell(
    time: Res<Time>,
    (falling, fallen, cover): (Res<Falling>, Res<Fallen>, Res<Cover>),
    wind: Res<Wind>,
    globe: Option<Res<Globe>>,
    (day, roofed): (Option<Res<Day>>, Option<Res<Roofed>>),
    flash: Res<super::lightning::Flash>,
    eye: Query<&GlobalTransform, With<Eye>>,
    followed: Query<&GlobalTransform, With<Followed>>,
    flying: Query<(), With<crate::craft::ship::Aboard>>,
    (pools, night): (Query<Lit>, Option<Res<Night>>),
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut carried: Local<Carried>,
) {
    let (Some(globe), Some(day), Ok(eye)) = (globe, day, eye.single()) else {
        return;
    };
    if !falling.any() && !fallen.any() && falling.murk <= 0.0 {
        carried.was = None;
        return;
    }
    let (at, t, dt) = (
        eye.translation(),
        time.elapsed_secs_wrapped(),
        time.delta_secs(),
    );
    let goes = followed.single().map_or(at, GlobalTransform::translation);
    let went = carried
        .was
        .map_or(Vec3::ZERO, |was| (goes - was) / dt.max(1e-3));
    carried.was = Some(goes);
    // The world moved about the eye is no way it went.
    if went.length() < 2_000.0 {
        let eased = 1.0 - (-10.0 * dt).exp();
        carried.going = carried.going.lerp(went, eased);
    }
    let blows = wind.at(at.xz() + globe.tiled_origin(), 0.0, t) * (1.0 + 0.8 * falling.storm);
    let rain = blows * RAIN_BLOWN - Vec3::Y * RAIN_FALLS;
    let snow = blows * SNOW_BLOWN - Vec3::Y * SNOW_FALLS;
    let dust = blows * DUST_BLOWN * (0.5 + 0.5 * falling.dust);
    let each = [rain, rain * 1.18, snow, snow * 0.72, dust];
    for (by, way) in carried.by.iter_mut().zip(each) {
        *by = (*by + way * dt).rem_euclid(Vec3::splat(BOX * 2.0));
    }
    carried.lid += wind.at(at.xz() + globe.tiled_origin(), 1.0, t).xz() * (dt / LID_OVER);
    let under = roofed.as_ref().map_or(0.0, |roofed| roofed.0);
    let speed = carried.going.length();
    let cabin = cabin(!flying.is_empty(), under, speed);
    let (_, lamp) = crate::world::clouds::lamp(&day);
    let grey = Vec3::splat(lamp.dot(LUMA));
    let high = 0.35 + 0.65 * smooth(0.0, 0.5, day.sun().y.abs());
    let lid = lamp.lerp(grey, LID_GREY) * (LID * high * (1.0 - 0.3 * falling.storm))
        + Vec3::splat(LID_LEAST);
    let light = (lamp.lerp(grey, LIT_GREY) * LIT * (1.0 - 0.45 * falling.murk)
        + Vec3::splat(LIT_LEAST)
        + Vec3::splat(flash.lux * LIT_FLASH))
        * LIT_TINT;
    let dark = night.map_or(0.0, |night| night.0);
    let lamps = match falling.rain > LEAST && dark > 0.0 {
        true => nearest(
            at,
            pools.iter().map(|(placed, pool, light)| {
                let colour = light.color.to_linear().to_vec3();
                let pale = colour.lerp(Vec3::splat(colour.dot(LUMA)), LAMP_PALE);
                let candela = pool.0 * dark / (4.0 * std::f32::consts::PI);
                (placed.translation(), light.range, pale * candela * LIT)
            }),
        ),
        false => [(Vec3::ZERO, 0.0, Vec3::ZERO); LAMPS],
    };
    let cells = cover.middle();
    let origin = globe.tiled_origin();
    let (by, lid_at) = (carried.by, carried.lid);
    let mut values = [Vec4::ZERO; SLOTS];
    let first = [
        Vec4::new(falling.rain, falling.snow, falling.dust, cabin),
        by[0].extend(t),
        by[1].extend(fallen.wet),
        by[2].extend(fallen.snow),
        by[3].extend(0.0),
        by[4].extend(fallen.pools),
        (rain - carried.going).extend(0.0),
        (dust - carried.going).extend(0.0),
        light.extend(falling.murk),
        Vec4::new(cells.x as f32, cells.y as f32, lid_at.x, lid_at.y),
        Vec4::new(origin.x, origin.y, f32::from(u8::from(globe.land.sea)), SEA),
        at.extend(dark),
        (lid * LID_TINT).extend(0.0),
        flash.toward.extend(flash.lux * LID_FLASH),
    ];
    values[..first.len()].copy_from_slice(&first);
    for (n, (at, reach, light)) in lamps.into_iter().enumerate() {
        values[first.len() + n] = at.extend(reach);
        values[first.len() + LAMPS + n] = light.extend(0.0);
    }
    crate::base::held::put_all(&mut buffers, &FALLING, &values);
}

/// Of the light's lux, the candelas a square metre a falling drop is seen at,
/// and what it is seen at with no light at all.
const LIT: f32 = 0.07;
const LIT_LEAST: f32 = 4.0;
const LIT_FLASH: f32 = 0.04;
/// As the lid over it is, by the same, and its colour.
const LID: f32 = 0.05;
const LID_LEAST: f32 = 3.0;
const LID_GREY: f32 = 0.9;
const LID_FLASH: f32 = 0.05;
const LID_TINT: Vec3 = Vec3::new(0.94, 0.98, 1.04);
/// Metres over the eye it is taken to go by at.
const LID_OVER: f32 = 900.0;
/// Under cloud drops are lit by the grey sky rather than the sun's colour,
/// and seen a little cool.
const LIT_GREY: f32 = 0.85;
const LIT_TINT: Vec3 = Vec3::new(0.9, 0.96, 1.06);
const LUMA: Vec3 = Vec3::new(0.21, 0.72, 0.07);
/// The street lamps nearest the eye that light the rain, and how much of
/// their colour a drop keeps.
const LAMPS: usize = 4;
const LAMP_PALE: f32 = 0.55;

/// Of `lamps`, where each is, its reach and its light, the [`LAMPS`] nearest
/// `eye` within their reach.
fn nearest(
    eye: Vec3,
    lamps: impl Iterator<Item = (Vec3, f32, Vec3)>,
) -> [(Vec3, f32, Vec3); LAMPS] {
    let mut kept = [(Vec3::ZERO, 0.0, Vec3::ZERO); LAMPS];
    let mut far = [f32::INFINITY; LAMPS];
    for lamp in lamps {
        let d = lamp.0.distance(eye) - lamp.1;
        if d > BOX * 0.5 || lamp.2 == Vec3::ZERO {
            continue;
        }
        if let Some(n) = far.iter().position(|&f| d < f) {
            far.copy_within(n..LAMPS - 1, n + 1);
            kept.copy_within(n..LAMPS - 1, n + 1);
            far[n] = d;
            kept[n] = lamp;
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::clouds::{CALM, DUST_STORM, FAIR, RAIN, STORM};

    #[test]
    fn rain_falls_on_the_decks_and_snow_where_it_is_cold() {
        let home = falling(&RAIN, RAIN.rain(), 3_500.0, 0.0, 0.0, 18.6);
        assert!(home.rain > 0.9 && home.snow < 0.05, "{home:?}");
        let pole = falling(&RAIN, RAIN.rain(), 10.0, 8.0, 0.0, -20.0);
        assert!(pole.snow > 0.9 && pole.rain < 0.05, "{pole:?}");
        let peak = falling(&RAIN, RAIN.rain(), 1_450.0, 1_440.0, 1.0, 18.6);
        assert!(peak.snow > 0.9, "{peak:?}");
        assert_eq!(
            falling(&FAIR, FAIR.rain(), 10.0, 8.0, 0.0, -20.0),
            Falling::default()
        );
        assert_eq!(
            falling(&RAIN, RAIN.rain(), 9_000.0, 0.0, 0.0, 18.6).rain,
            0.0,
            "none over the rain"
        );
    }

    #[test]
    fn the_sky_closes_over_as_it_rains_and_not_over_the_cloud() {
        let at = |wet: f32, up: f32| falling(&RAIN, wet, up, 0.0, 0.0, 18.6).murk;
        assert_eq!(at(0.0, 10.0), 0.0);
        assert_eq!(at(1.0, 10.0), 1.0);
        assert_eq!(at(1.0, 3_500.0), 1.0, "over the city");
        assert_eq!(at(1.0, 8_000.0), 0.0, "over the cloud");
        assert!(at(1.0, -2.0) > 0.0, "and from under the sea");
        for n in 0..100 {
            let step = at(n as f32 / 100.0 + 0.01, 10.0) - at(n as f32 / 100.0, 10.0);
            assert!((0.0..0.03).contains(&step));
        }
    }

    #[test]
    fn rain_falls_and_puddles_stand_about_one_running_under_a_wing() {
        assert_eq!(cabin(false, 1.0, 7.0), 0.0);
        assert_eq!(cabin(true, 1.0, OUTRUNS), CABIN);
        assert_eq!(cabin(true, 0.0, OUTRUNS), 0.0);
    }

    #[test]
    fn only_a_storm_thunders() {
        assert!(falling(&STORM, STORM.rain(), 10.0, 0.0, 0.0, 18.6).storm > 0.5);
        assert_eq!(falling(&RAIN, RAIN.rain(), 10.0, 0.0, 0.0, 18.6).storm, 0.0);
    }

    #[test]
    fn dust_blows_in_a_dust_storm_and_by_the_ground() {
        assert!(falling(&DUST_STORM, DUST_STORM.rain(), 102.0, 100.0, 0.0, 5.0).dust > 0.95);
        assert_eq!(
            falling(&DUST_STORM, DUST_STORM.rain(), 900.0, 100.0, 0.0, 5.0).dust,
            0.0
        );
        let calm = falling(&CALM, CALM.rain(), 102.0, 100.0, 0.0, 5.0).dust;
        assert!((0.1..0.3).contains(&calm), "{calm}");
    }

    #[test]
    fn the_rain_is_lit_by_the_nearest_lamps_in_reach() {
        let lamp = |x: f32| (Vec3::new(x, 0.0, 0.0), 26.0, Vec3::ONE);
        let kept = nearest(
            Vec3::ZERO,
            [50.0, 3.0, 9.0, 1.0, 30.0, 6.0, 20.0].map(lamp).into_iter(),
        );
        let at: Vec<f32> = kept.iter().map(|(at, ..)| at.x).collect();
        assert_eq!(at, [1.0, 3.0, 6.0, 9.0]);
        let none = nearest(Vec3::ZERO, [lamp(80.0)].into_iter());
        assert!(none.iter().all(|(_, reach, _)| *reach == 0.0));
    }

    #[test]
    fn the_box_repeats_within_the_step_the_world_moves_by() {
        assert_eq!(crate::world::anchor::STEP % BOX, 0.0);
    }
}
