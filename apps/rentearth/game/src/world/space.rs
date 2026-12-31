//! Out of the air. Above [`SPACE_AT`] the ship has left the flat ground for
//! the planet's own coordinates, and the planets are drawn whole round it,
//! each by `globe.wesl` from its [`Surface`].

use bevy::asset::uuid_handle;
use bevy::light::{NotShadowCaster, NotShadowReceiver, light_consts};
use bevy::math::{DQuat, DVec3};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, RenderPipelineDescriptor, ShaderType,
    SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use kbve_proto::kbve::map::v1::{Body as BodyRow, BodyKind, BodyLook};

use crate::actors::camera::{Eye, Followed};
use crate::world::afar::PICTURES;
use crate::world::planet::Globe;
use crate::world::terrain::SEA;
use crate::world::terrain::land::{Land, OCHRE, STARTER};

/// Metres up at which the fighter is out of the air, and at which, coming
/// down, it is back in it: apart, so it is not thrown between the two.
pub const SPACE_AT: f32 = 20_000.0;
pub const BACK_AT: f32 = 18_000.0;
/// Metres over home a course for it heads to before it goes straight down.
const OVER_HOME: f32 = 25_000.0;
/// Past this a planet is drawn nearer and smaller to match, its place kept a
/// number fine enough to draw; further ones still drawn further. Past the
/// home planet's middle from [`LAID_TO`] up, so its ball and air stand at
/// one scale.
const FAR: f64 = 14_000_000.0;
/// Metres up to which the ball of the planet below is laid over what is drawn
/// rather than among it.
const LAID_TO: f32 = 6_000_000.0;
const HOME_LINE: Color = Color::srgba(1.0, 0.8, 0.3, 0.6);
/// Of the radius, how far past the ball its air's shell is drawn.
const SHELL: f32 = 1.025;
const LAND_AFAR: Handle<Shader> = uuid_handle!("8d1c5e2a-7b93-4f60-a4d8-2e9b61c07f35");
const SHADER: Handle<Shader> = uuid_handle!("e2b7c94a-31d6-4f0b-8a5e-6c1d93f2a7b4");
/// Given to an opaque material of ours for the meshlet prepass (`unmeshed.wesl`).
#[cfg(feature = "meshlets")]
pub(crate) const UNMESHED: Handle<Shader> = uuid_handle!("5f0a8e3c-92d1-4b7e-a6c4-1d38e7b25f90");

/// The planet's land as the map bakes it, all of it, once it is baked.
#[derive(Resource)]
pub struct WholeLand(pub Handle<Image>);

/// How a planet looks from out of the air; `globe.wesl` reads it as it is.
#[derive(ShaderType, Clone, Debug, Default)]
pub struct Surface {
    /// x: seas, y: craters, z: rifts, w: seed.
    kind: Vec4,
    low: Vec4,
    high: Vec4,
    accent: Vec4,
    deep: Vec4,
    shallows: Vec4,
    /// w: the |sine of latitude| its caps start at.
    ice: Vec4,
    /// w: how thick its air glows.
    air: Vec4,
    dusk: Vec4,
    /// w: the cover's threshold, higher for less.
    cloud: Vec4,
}

fn rgb(colour: Option<&kbve_proto::kbve::common::v1::Color>, w: f32) -> Vec4 {
    colour.map_or(Vec4::new(0.0, 0.0, 0.0, w), |c| Vec4::new(c.r, c.g, c.b, w))
}

impl Surface {
    /// Its cloud's seed and cover threshold (`cloud_map`).
    pub(crate) fn clouded(&self) -> (f32, f32) {
        (self.kind.w, self.cloud.w)
    }

    /// As its body's row has it.
    pub fn of(look: &BodyLook) -> Self {
        Surface {
            kind: Vec4::new(
                f32::from(u8::from(look.seas)),
                look.craters,
                look.rifts,
                look.seed,
            ),
            low: rgb(look.low.as_ref(), 0.0),
            high: rgb(look.high.as_ref(), 0.0),
            accent: rgb(look.accent.as_ref(), 0.0),
            deep: rgb(look.deep.as_ref(), 0.0),
            shallows: rgb(look.shallows.as_ref(), 0.0),
            ice: rgb(look.ice.as_ref(), look.ice_from),
            air: rgb(look.air.as_ref(), look.air_glow),
            dusk: rgb(look.dusk.as_ref(), 0.0),
            cloud: rgb(look.cloud.as_ref(), look.cloud_above),
        }
    }
}

/// A planet drawn from out of the air: its middle from home's, in home's
/// axes, its radius, its look, and whether its land is the map's.
pub struct Body {
    /// Its row's ref, which a save names it by.
    pub key: &'static str,
    pub name: &'static str,
    pub centre: DVec3,
    pub radius: f64,
    pub surface: Surface,
    pub mapped: bool,
    pub land: Land,
    /// Its pull at its ground, m/s².
    pub gravity: f64,
    /// Whether a ship may come down on it: else it is held off its ground.
    pub landable: bool,
}

/// What the world around a place does to a ship there: the pull of the
/// nearest body, in home's axes, and its air, 1 at the ground and 0 out of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub pull: DVec3,
    pub air: f32,
}

/// How thick air is `up` metres over the ground: 1 there, nought at [`SPACE_AT`].
pub fn air_at(up: f64) -> f32 {
    let left = (1.0 - up / f64::from(SPACE_AT)).clamp(0.0, 1.0);
    (left * left) as f32
}

/// Every planet drawn from out of the air, home first.
#[derive(Resource)]
pub struct Bodies(pub Vec<Body>);

/// A body's row of `docs/mapdb/bodies`.
pub fn row(key: &str) -> &'static BodyRow {
    crate::base::rows::maps()
        .bodies
        .iter()
        .find(|body| body.r#ref == key)
        .unwrap_or_else(|| panic!("no body row {key:?} in docs/mapdb/bodies"))
}

/// The planet the game starts on, which the reader holds to one, turning.
pub fn home() -> &'static BodyRow {
    rows_where(|body| body.home, "home")
}

/// The system's one star, which the reader holds to be lit.
pub fn star() -> &'static BodyRow {
    rows_where(|body| body.kind() == BodyKind::Star, "star")
}

fn rows_where(is: impl Fn(&BodyRow) -> bool, what: &str) -> &'static BodyRow {
    crate::base::rows::maps()
        .bodies
        .iter()
        .find(|body| is(body))
        .unwrap_or_else(|| panic!("no {what} row in docs/mapdb/bodies"))
}

/// Where a body stands in the system's frame, from home's middle: the row's
/// `at`, or `month` round its orbit.
fn placed(body: &BodyRow, month: f64) -> DVec3 {
    match (&body.at, &body.orbit) {
        (Some(at), _) => DVec3::new(at.x, at.y, at.z),
        (None, Some(orbit)) => crate::world::moon::round(orbit, month),
        (None, None) => DVec3::ZERO,
    }
}

/// Ochre, the dry world: a little over half home's size, 400,000 km off.
pub fn ochre_at() -> DVec3 {
    placed(row("ochre"), 0.0)
}

pub fn ochre_radius() -> f64 {
    row("ochre").radius_m
}

/// Home first, then the other planets, then the moons, each kind by ref.
fn drawn_rows() -> impl Iterator<Item = &'static BodyRow> {
    let rows = &crate::base::rows::maps().bodies;
    let home = rows.iter().filter(|body| body.home);
    let planets = rows
        .iter()
        .filter(|body| body.kind() == BodyKind::Planet && !body.home);
    let moons = rows.iter().filter(|body| body.kind() == BodyKind::Moon);
    home.chain(planets).chain(moons)
}

impl Bodies {
    pub(crate) fn of(globe: &Globe) -> Self {
        Bodies(
            drawn_rows()
                .map(|body| Body {
                    key: body.r#ref.as_str(),
                    name: body.name.as_str(),
                    centre: placed(body, body.orbit.map_or(0.0, |orbit| orbit.phase)),
                    radius: match body.home {
                        true => globe.planet.radius,
                        false => body.radius_m,
                    },
                    surface: Surface::of(&body.look.unwrap_or_default()),
                    mapped: body.look.is_some_and(|look| look.mapped),
                    land: match body.home {
                        true => STARTER,
                        false => OCHRE,
                    },
                    gravity: body.gravity,
                    landable: body.landable,
                })
                .collect(),
        )
    }

    /// Where the body a row names is among them.
    pub fn index(&self, key: &str) -> Option<usize> {
        self.0.iter().position(|body| body.key == key)
    }
}

impl Bodies {
    /// Metres from `at` down to the nearest planet's ground.
    pub fn clearance(&self, at: DVec3) -> f64 {
        self.0
            .iter()
            .map(|body| at.distance(body.centre) - body.radius)
            .fold(f64::INFINITY, f64::min)
    }

    /// The pull and air at `at`, from the body whose ground is nearest.
    pub fn near(&self, at: DVec3) -> Option<Near> {
        let body = self.0.iter().min_by(|a, b| {
            let over = |body: &Body| at.distance(body.centre) - body.radius;
            over(a).total_cmp(&over(b))
        })?;
        let off = at - body.centre;
        let away = off.length().max(body.radius);
        let fall = body.gravity * (body.radius / away).powi(2);
        Some(Near {
            pull: -off.try_normalize()? * fall,
            air: air_at(away - body.radius),
        })
    }

    /// A planet but the one the world is on, `on`, that `at` has come within
    /// `held` of the ground of, with the way out from its middle there.
    pub fn under(&self, at: DVec3, held: f64, on: usize) -> Option<(usize, &Body, DVec3)> {
        self.0
            .iter()
            .enumerate()
            .filter(|(n, _)| *n != on)
            .find_map(|(n, body)| {
                let off = at - body.centre;
                (off.length() < body.radius + held).then(|| (n, body, off.normalize()))
            })
    }
}

/// What a course out of the air is set for: one of [`Bodies`] or the station.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bearing {
    Body(usize),
    Station,
}

impl Bearing {
    /// Its middle from home's, in home's axes, and how far over that its
    /// ground is.
    pub fn lies(self, bodies: &Bodies) -> Option<(DVec3, f64)> {
        match self {
            Bearing::Body(n) => bodies.0.get(n).map(|body| (body.centre, body.radius)),
            Bearing::Station => crate::places::station::orbit().map(|at| (at, 0.0)),
        }
    }

    /// Where a course for it heads from `at`, from home's middle: over home,
    /// then straight down, so it comes down by the city; another planet's
    /// middle.
    pub fn aim(self, bodies: &Bodies, at: DVec3) -> Option<DVec3> {
        match self {
            Bearing::Body(0) => {
                let over = Globe::home().out(Vec3::Y * (SEA + OVER_HOME));
                Some(match at.distance(over) < OVER_HOME as f64 {
                    true => DVec3::ZERO,
                    false => over,
                })
            }
            _ => self.lies(bodies).map(|(centre, _)| centre),
        }
    }

    pub fn all(bodies: &Bodies) -> impl Iterator<Item = Bearing> {
        (0..bodies.0.len())
            .map(Bearing::Body)
            .chain(std::iter::once(Bearing::Station))
    }
}

/// The course the pilot has set out of the air: C sets it for the mark
/// nearest ahead and lets it go again, as do A, D, docking and coming down
/// into the air.
#[derive(Resource, Default)]
pub struct Course(pub Option<Bearing>);

/// The travel drive, J out of the air: its pace grows with the way to what
/// is nearest, and it drops out in the air or by a station.
#[derive(Resource, Default)]
pub struct Drive(pub bool);

impl Course {
    /// The way in the world, from `at`, that the course is set for.
    pub fn way(&self, at: DVec3, bodies: &Bodies, globe: &Globe) -> Option<Vec3> {
        let to = self.0?.aim(bodies, at)?;
        globe.turned((to - at).try_normalize()?).try_normalize()
    }
}

/// How far off a body `away` metres off is drawn: as it is up to [`FAR`],
/// then nearer by a log, so a further one is still drawn further.
fn squeezed(away: f64) -> f64 {
    match away <= FAR {
        true => away,
        false => FAR * (1.0 + (away / FAR).ln()),
    }
}

/// Where a body whose middle is `away` from the eye is drawn from it, and
/// the share of its size it is drawn at, so it is seen as wide.
fn drawn_at(away: DVec3) -> (DVec3, f64) {
    let scale = squeezed(away.length()) / away.length();
    (away * scale, scale)
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(GlobedKey)]
struct Globed {
    /// What changes each frame, as `globe.wesl`'s `Look` (`base::held`).
    #[storage(0, read_only)]
    look: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    whole: Option<Handle<Image>>,
    #[uniform(3)]
    surface: Surface,
    #[texture(4, dimension = "cube")]
    #[sampler(5)]
    clouds: Handle<Image>,
    #[storage(6, read_only)]
    overhead: Handle<ShaderBuffer>,
    #[texture(7)]
    #[sampler(8)]
    seen: Handle<Image>,
    /// The land about the point under the eye (`afar`).
    #[texture(9, dimension = "2d_array")]
    #[sampler(13)]
    near_one: Handle<Image>,
    #[texture(10, dimension = "2d_array")]
    near_two: Handle<Image>,
    #[texture(11, dimension = "2d_array")]
    near_three: Handle<Image>,
    #[texture(12, dimension = "2d_array")]
    near_four: Handle<Image>,
    #[storage(14, read_only)]
    nearby: Handle<ShaderBuffer>,
    shell: bool,
    /// Laid over what is drawn, and under the sky's dome and its clouds.
    over: bool,
    under_sky: bool,
}

/// How many `Vec4`s `globe.wesl`'s `Look` is.
const LOOKS: usize = 7;

/// Whether the ball is laid over the world's ground: blended, and drawn
/// whatever stands in its way, the shader leaving out what is near.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlobedKey {
    over: bool,
}

impl From<&Globed> for GlobedKey {
    fn from(globed: &Globed) -> Self {
        GlobedKey { over: globed.over }
    }
}

impl Material for Globed {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match (self.shell, self.over) {
            (true, _) => AlphaMode::Add,
            (false, true) => AlphaMode::Blend,
            (false, false) => AlphaMode::Opaque,
        }
    }

    #[cfg(feature = "meshlets")]
    fn meshlet_mesh_prepass_fragment_shader() -> ShaderRef {
        UNMESHED.into()
    }

    #[cfg(feature = "meshlets")]
    fn meshlet_mesh_deferred_fragment_shader() -> ShaderRef {
        UNMESHED.into()
    }

    /// After the sea and before the dome (`clouds::Sky`), among what lets
    /// light through.
    fn depth_bias(&self) -> f32 {
        match self.under_sky {
            true => -2.0e7,
            false => 0.0,
        }
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.over
            && let Some(depth) = descriptor.depth_stencil.as_mut()
        {
            depth.depth_compare = Some(CompareFunction::Always);
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// On the air's shell round the ball.
#[derive(Component)]
struct Shell;
/// Radians across the ring that marks home.
const HOME_RING: f64 = 0.012;
/// Metres over home across which the ring comes in: nearer, it is a line
/// across the ground.
const RING_FROM: f32 = 400_000.0;
const RING_TO: f32 = 1_000_000.0;

/// Where the fighter is from the planet's middle, in the planet's own axes,
/// while it is out of the air; and the planet as it is then drawn.
#[derive(Resource, Default)]
pub struct Space {
    pub at: Option<DVec3>,
    pub ball: Option<Ball>,
}

impl Space {
    /// From where the world has the fighter, `at`, to where it is over the
    /// planet: nought in the air.
    pub fn lift(&self, globe: &Globe, at: Vec3) -> Vec3 {
        (self.at.and_then(|place| globe.back(place))).map_or(Vec3::ZERO, |place| place - at)
    }

    /// Where the world has a fighter that is at `over` the planet.
    pub fn enter(&mut self, globe: &Globe, over: Vec3) -> Vec3 {
        if over.y - SEA < SPACE_AT {
            self.at = None;
            return over;
        }
        self.at = Some(globe.out(over));
        over.with_y(SEA + SPACE_AT)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Ball {
    pub centre: Vec3,
    /// Of its true size.
    pub scale: f32,
}

/// On a planet's ball or shell, with which of [`Bodies`] it is.
#[derive(Component)]
struct Drawn(usize);

/// On what is out of the air itself and placed there by its own system, not
/// left behind on the ground: an orbiting station.
#[derive(Component)]
pub struct Aloft;

/// On what is left behind on the ground while the fighter is out of the air,
/// with how it was seen before.
#[derive(Component)]
struct Grounded(Visibility);

/// Metres from the fighter past which a thing is the ground's and not its
/// own: its shots and its drone stay with it.
const ITS_OWN: f32 = 5_000.0;

type Left<'a> = (Entity, &'a Transform, &'a mut Visibility);
type Leavable = (
    Without<Camera>,
    Without<ChildOf>,
    Without<Drawn>,
    Without<Aloft>,
    Without<Grounded>,
    Without<Node>,
    Without<DirectionalLight>,
);

/// The ball is drawn nearer than the planet is, to keep its place a number
/// fine enough to draw, so the ground left below stood in front of it: an
/// island a quarter of the planet across. What is not the fighter's own is
/// put out of sight until it is back in the air.
fn ground_out_of_sight(
    mut commands: Commands,
    space: Res<Space>,
    anchor: Query<&Transform, With<Followed>>,
    mut left: Query<Left, Leavable>,
    mut back: Query<(Entity, &Transform, &Grounded, &mut Visibility)>,
) {
    let anchor = anchor.single().ok().filter(|_| space.at.is_some());
    // Back in the air all of it is seen again; and out of it, whatever has
    // come up to the fighter since, as the sky's dome does a frame late.
    for (entity, at, grounded, mut seen) in &mut back {
        if anchor.is_none_or(|anchor| at.translation.distance(anchor.translation) <= ITS_OWN) {
            *seen = grounded.0;
            commands.entity(entity).try_remove::<Grounded>();
        }
    }
    let Some(anchor) = anchor else {
        return;
    };
    for (entity, at, mut seen) in &mut left {
        if *seen != Visibility::Hidden && at.translation.distance(anchor.translation) > ITS_OWN {
            commands.entity(entity).try_insert(Grounded(*seen));
            *seen = Visibility::Hidden;
        }
    }
}

/// Which of the bodies the ship has flown into the air of, for the world to
/// be laid on it under the ship ([`land_on`]).
#[derive(Resource, Default)]
pub struct Landfall(pub Option<usize>);

/// While the world is on another planet: home's world as it was left, and
/// the other's as it was first laid there, whose places home's things keep.
#[derive(Resource)]
struct Away {
    left: Globe,
    landed: Globe,
}

/// On what was home's and is put away, still and unseen, while the world is
/// on another planet.
#[derive(Component)]
pub(crate) struct Stowed;

/// The world laid on body `body` under the ship, out of the air over it.
/// Leaving home, everything of home's not the ship's own is stowed where it
/// is; back on home, the world goes back to the plane it was left on and it
/// comes out again as it was.
pub fn land_on(world: &mut World, globe: Globe, body: usize) {
    let Some(at) = world.get_resource::<Space>().and_then(|space| space.at) else {
        return;
    };
    let Some((centre, radius, land)) = world
        .get_resource::<Bodies>()
        .and_then(|bodies| bodies.0.get(body))
        .map(|b| (b.centre, b.radius, b.land))
    else {
        return;
    };
    if body == 0 {
        match world.remove_resource::<Away>() {
            Some(away) => {
                let mut landed = away.landed;
                landed.lays = globe.lays.wrapping_add(1);
                crate::world::anchor::move_to(world, landed);
                let mut left = away.left;
                left.lays = landed.lays.wrapping_add(1);
                crate::world::anchor::move_to(world, left);
                bring_out(world);
            }
            None => {
                let mut home = *Globe::home();
                home.lays = globe.lays;
                crate::world::anchor::move_to(world, home.laid_over(home.grounded(at)));
            }
        }
        info!("space: the world is home's again");
        return;
    }
    if globe.body == 0 {
        stow(world);
    }
    let to = globe.landing(body, centre, radius, land, at);
    match world.get_resource_mut::<Away>() {
        Some(mut away) => away.landed = to,
        None => world.insert_resource(Away {
            left: globe,
            landed: to,
        }),
    }
    crate::world::anchor::move_to(world, to);
    info!("space: the world is laid on body {body}");
}

/// Everything placed farther from the ship than its own, but the player,
/// stowed with all it holds.
fn stow(world: &mut World) {
    let Ok(ship) = world
        .query_filtered::<&Transform, With<Followed>>()
        .single(world)
        .map(|at| at.translation)
    else {
        return;
    };
    let far: Vec<Entity> = world
        .query_filtered::<(Entity, &Transform), (
            Without<ChildOf>,
            Without<Node>,
            Without<Camera>,
            Without<crate::world::anchor::Unmoored>,
            Without<Drawn>,
            Without<DirectionalLight>,
            Without<bevy::light::Atmosphere>,
            Without<crate::actors::people::Player>,
            Without<Followed>,
            Without<crate::places::station::Station>,
        )>()
        .iter(world)
        .filter(|(_, at)| at.translation.distance(ship) > ITS_OWN)
        .map(|(entity, _)| entity)
        .collect();
    for &entity in &far {
        world
            .entity_mut(entity)
            .insert(Stowed)
            .insert_recursive::<Children>(bevy::ecs::entity_disabling::Disabled);
    }
    info!("space: {} of home's things stowed", far.len());
}

fn bring_out(world: &mut World) {
    let stowed: Vec<Entity> = world
        .query_filtered::<Entity, (With<Stowed>, Allow<bevy::ecs::entity_disabling::Disabled>)>()
        .iter(world)
        .collect();
    for entity in stowed {
        world
            .entity_mut(entity)
            .remove::<Stowed>()
            .remove_recursive::<Children, bevy::ecs::entity_disabling::Disabled>();
    }
}

/// Home's ring, as ways out from the planet's middle along the planet's
/// axes: turned into the world's as it is laid when drawn.
#[derive(Resource)]
struct Sectors {
    home: Vec<DVec3>,
}

pub struct SpacePlugin;

impl Plugin for SpacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Space>()
            .init_resource::<Course>()
            .init_resource::<Drive>()
            .init_resource::<Landfall>()
            .add_plugins(MaterialPlugin::<Globed>::default())
            .add_systems(Startup, (compile, spawn))
            .add_systems(Update, (start_out, ground_out_of_sight, steer))
            .add_systems(Update, approach.after(crate::base::Phase::Fly))
            .add_systems(PostUpdate, draw.in_set(crate::base::Phase::Framed));
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &LAND_AFAR,
        Shader::from_wesl(
            include_str!("terrain/land_afar.wesl"),
            "rentearth/terrain/land_afar.wesl".to_owned(),
        ),
    );
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("globe.wesl"),
            "rentearth/globe.wesl".to_owned(),
        ),
    );
    #[cfg(feature = "meshlets")]
    let _ = shaders.insert(
        &UNMESHED,
        Shader::from_wesl(
            include_str!("unmeshed.wesl"),
            "rentearth/unmeshed.wesl".to_owned(),
        ),
    );
}

fn spawn(
    mut commands: Commands,
    globe: Res<Globe>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Globed>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let ball = meshes.add(Sphere::new(1.0).mesh().ico(72).unwrap());
    let bodies = Bodies::of(&globe);
    for (n, body) in bodies.0.iter().enumerate() {
        for shell in [false, true] {
            let mut drawn = commands.spawn((
                Drawn(n),
                Name::new(format!(
                    "{} {}",
                    body.name,
                    ["ball", "shell"][usize::from(shell)]
                )),
                Mesh3d(ball.clone()),
                MeshMaterial3d(materials.add(Globed {
                    look: buffers.add(ShaderBuffer::new(
                        vec![Vec4::ZERO; LOOKS],
                        bevy::asset::RenderAssetUsages::default(),
                    )),
                    whole: None,
                    surface: body.surface.clone(),
                    clouds: crate::world::cloud_map::map(n),
                    overhead: crate::world::cloud_map::OVERHEAD,
                    seen: crate::world::cloud_map::SEEN,
                    near_one: PICTURES[0].clone(),
                    near_two: PICTURES[1].clone(),
                    near_three: PICTURES[2].clone(),
                    near_four: PICTURES[3].clone(),
                    nearby: crate::world::afar::HELD,
                    shell,
                    over: false,
                    under_sky: false,
                })),
                Visibility::Hidden,
                NotShadowCaster,
                NotShadowReceiver,
            ));
            if shell {
                drawn.insert(Shell);
            }
        }
    }
    commands.insert_resource(bodies);
    let up = DVec3::from_array(globe.planet.centre(globe.home));
    let aside = up.any_orthonormal_vector();
    let home = (0..=32)
        .map(|n| {
            let round = n as f64 / 32.0 * std::f64::consts::TAU;
            let rim = aside * round.cos() + up.cross(aside) * round.sin();
            (up + rim * HOME_RING).normalize()
        })
        .collect();
    commands.insert_resource(Sectors { home });
}

/// How far a save's place aboard has been taken up.
#[derive(Default, PartialEq)]
enum Resuming {
    #[default]
    Waiting,
    Sitting,
    Launching,
    /// Out by the station, for its pad: frames waited for it to hold still.
    Berthing(u8),
    Landing,
    Done,
}

/// Frames a docked station is given to put its colliders where it stands
/// before the ship is set down on it.
const BERTH_FRAMES: u8 = 3;
/// Metres over a pad's deck the ship is let down from, and below its feet
/// the deck must be.
const BERTH_OVER: f32 = 12.0;
const BERTH_REACH: f32 = 20.0;
/// Over the cantina door's foot the ground may stand, so the ship is set
/// down on the pads and not on the station's roofs.
const BERTH_FLOOR: f32 = 2.0;
/// Headings tried on each pad, for one the ship's feet all stand on.
const BERTH_TURNS: usize = 24;

/// A save's world kept aboard out of the air (`kept`) is taken up behind the
/// loading screen once the city is in: the player at the starship's helm,
/// the crew aboard, launched at once and over where it was, no lower than
/// out of the air, the world laid on the planet under it. Kept on the
/// station, it is set down on the pad by the cantina.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn start_out(
    mut commands: Commands,
    globe: Res<Globe>,
    mut space: ResMut<Space>,
    mut ships: Query<
        (
            Entity,
            &mut Transform,
            &mut crate::craft::ship::Ship,
            Has<crate::craft::ship::Parked>,
        ),
        With<crate::craft::starship::Starship>,
    >,
    station: Query<
        &Transform,
        (
            With<crate::places::station::Station>,
            Without<crate::craft::starship::Starship>,
        ),
    >,
    (docking, rig, hulls, spatial, colliders, mut frames): (
        Option<Res<crate::places::station::Docking>>,
        Option<Res<crate::craft::launch::Rig>>,
        Query<
            &Transform,
            (
                Without<crate::craft::starship::Starship>,
                Without<crate::places::station::Station>,
            ),
        >,
        avian3d::prelude::SpatialQuery,
        Query<&avian3d::prelude::ColliderOf>,
        MessageWriter<crate::actors::camera::Frame>,
    ),
    pilot: Query<&crate::craft::ship::Aboard, With<crate::actors::people::Player>>,
    seated: Query<
        (),
        (
            With<crate::actors::people::Player>,
            With<crate::craft::seat::Sitting>,
        ),
    >,
    mut crew: Query<
        (
            Has<crate::craft::seat::Sitting>,
            Option<&mut crate::actors::crew::Boarding>,
        ),
        With<crate::actors::people::Ally>,
    >,
    arrival: Option<Res<crate::places::city::Arrival>>,
    (bodies, mut landfall, mut launch, mut sit): (
        Option<Res<Bodies>>,
        ResMut<Landfall>,
        ResMut<crate::craft::launch::Launch>,
        MessageWriter<crate::craft::seat::SitPlayer>,
    ),
    mut resuming: Local<Resuming>,
) {
    let arrived = matches!(
        arrival.as_deref(),
        Some(crate::places::city::Arrival::Arrived)
    );
    if *resuming == Resuming::Done || !arrived {
        return;
    }
    let home = DVec3::from_array(globe.planet.centre(globe.home));
    let least = f64::from(SPACE_AT) + 1_000.0;
    let kept = crate::world::kept::loaded().place.as_ref();
    let Some((over, out, up)) = kept.and_then(|place| {
        let taken = crate::world::kept::taken_up(place, bodies.as_deref()?, home, least).map(
            |(n, at, up)| match n == 0 && !crate::world::kept::by_station(place) {
                true => (
                    n,
                    crate::world::spin::turn(crate::world::spin::now()) * at,
                    up,
                ),
                false => (n, at, up),
            },
        );
        if taken.is_none() {
            warn!(
                "space: the kept place over {:?} is nowhere known",
                place.over
            );
        }
        taken
    }) else {
        *resuming = Resuming::Done;
        commands.insert_resource(crate::world::kept::Resumed);
        return;
    };
    let berthed = kept.is_some_and(crate::world::kept::on_station);
    let Ok((ship, mut at, mut flown, parked)) = ships.single_mut() else {
        return;
    };
    let done = |commands: &mut Commands, resuming: &mut Resuming| {
        *resuming = Resuming::Done;
        commands.insert_resource(crate::world::kept::Resumed);
    };
    match *resuming {
        Resuming::Waiting => {
            sit.write(default());
            *resuming = Resuming::Sitting;
        }
        Resuming::Sitting => {
            for (_, boarding) in &mut crew {
                if let Some(mut boarding) = boarding {
                    boarding.bring();
                }
            }
            let ready = crew.iter().all(|(sat, boarding)| sat && boarding.is_none());
            if !seated.is_empty() && ready && launch.launch() {
                launch.hurry();
                *resuming = Resuming::Launching;
            }
        }
        Resuming::Launching => {
            if launch.moving() || !pilot.single().is_ok_and(|aboard| aboard.ship() == ship) {
                return;
            }
            at.translation.y = SPACE_AT;
            space.at = Some(out);
            if over != globe.body {
                landfall.0 = Some(over);
            }
            // Geared as if it had climbed there.
            flown.clear = up as f32;
            let station = kept
                .filter(|place| crate::world::kept::by_station(place))
                .and_then(|_| crate::places::station::orbit());
            if let Some(station) = station {
                let way = globe.turned((station - out).normalize_or_zero());
                if way.xz() != Vec2::ZERO {
                    flown.heading = (-way.x).atan2(-way.z);
                    at.rotation = Quat::from_rotation_y(flown.heading);
                    flown.free = None;
                    // The aim with it, or the mouse turns it back.
                    frames.write(crate::actors::camera::Frame {
                        yaw: Some(flown.heading),
                        ..default()
                    });
                }
            }
            match berthed {
                true => *resuming = Resuming::Berthing(0),
                false => done(&mut commands, &mut resuming),
            }
        }
        Resuming::Berthing(waited) => {
            let docked = docking.as_ref().is_some_and(|d| d.zone.is_some());
            let (Ok(stands), Some(rig)) = (station.single(), rig.as_deref()) else {
                return;
            };
            let (Ok(hull), Some(shape)) = (hulls.get(rig.hull), crate::craft::starship::laid_out())
            else {
                return;
            };
            if !docked || waited < BERTH_FRAMES {
                *resuming = Resuming::Berthing(waited + docked as u8);
                return;
            }
            let ours = |e: Entity| colliders.get(e).is_ok_and(|of| of.body == rig.root);
            let Some((heading, pose)) = berth(&spatial, &ours, *hull, shape, stands.translation)
            else {
                return;
            };
            at.translation = pose.translation;
            flown.heading = heading;
            flown.free = None;
            frames.write(crate::actors::camera::Frame {
                yaw: Some(heading),
                ..default()
            });
            flown.velocity = Vec3::ZERO;
            if launch.land() {
                *resuming = Resuming::Landing;
            }
        }
        Resuming::Landing => {
            if parked && launch.moving() {
                launch.hurry();
            }
            if parked && !launch.moving() {
                done(&mut commands, &mut resuming);
            }
        }
        Resuming::Done => {}
    }
}

/// A course for Meridian come to its docking zone, set down on a pad by the
/// cantina: the heading and place it sets down at, from the station, and
/// whether it is over the pad and coming down.
#[derive(Resource)]
pub struct Approach {
    heading: f32,
    pad: Vec3,
    down: bool,
}

/// Metres over its pad the ship comes across at before it comes down.
const APPROACH_HIGH: f32 = 150.0;
/// Its pace at most, and of what is left a second, as it comes in.
const APPROACH_PACE: f32 = 250.0;
const APPROACH_EASE: f32 = 0.8;

/// Flown in to a pad by the cantina at the end of a course for Meridian:
/// up over the decks, across, turned to the pad and down, then landed. The
/// pilot's keys take it back.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn approach(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut course: ResMut<Course>,
    docking: Option<Res<crate::places::station::Docking>>,
    (rig, mut launch, approach): (
        Option<Res<crate::craft::launch::Rig>>,
        ResMut<crate::craft::launch::Launch>,
        Option<ResMut<Approach>>,
    ),
    station: Query<
        &Transform,
        (
            With<crate::places::station::Station>,
            Without<crate::craft::starship::Starship>,
        ),
    >,
    mut ships: Query<
        (&mut Transform, &mut crate::craft::ship::Ship),
        (
            With<crate::craft::starship::Starship>,
            Without<crate::craft::ship::Parked>,
        ),
    >,
    hulls: Query<
        &Transform,
        (
            Without<crate::craft::starship::Starship>,
            Without<crate::places::station::Station>,
        ),
    >,
    (spatial, colliders): (
        avian3d::prelude::SpatialQuery,
        Query<&avian3d::prelude::ColliderOf>,
    ),
    pilots: Query<(), With<crate::craft::ship::Aboard>>,
) {
    let docked = docking.is_some_and(|d| d.zone.is_some());
    let asked = docked && course.0 == Some(Bearing::Station);
    let flown = rig
        .as_deref()
        .and_then(|rig| Some((rig, ships.get_mut(rig.root).ok()?)));
    let (Some((rig, (mut at, mut ship))), Ok(stands)) = (flown, station.single()) else {
        if asked {
            course.0 = None;
        }
        if approach.is_some() {
            commands.remove_resource::<Approach>();
        }
        return;
    };
    let Some(mut approach) = approach else {
        if !asked || launch.moving() {
            return;
        }
        course.0 = None;
        let (Ok(hull), Some(shape)) = (hulls.get(rig.hull), crate::craft::starship::laid_out())
        else {
            return;
        };
        let ours = |e: Entity| colliders.get(e).is_ok_and(|of| of.body == rig.root);
        if let Some((heading, pose)) = berth(&spatial, &ours, *hull, shape, stands.translation) {
            commands.insert_resource(Approach {
                heading,
                pad: pose.translation - stands.translation,
                down: false,
            });
        }
        return;
    };
    let keyed = [
        KeyCode::KeyW,
        KeyCode::KeyA,
        KeyCode::KeyS,
        KeyCode::KeyD,
        KeyCode::Space,
        KeyCode::ControlLeft,
    ];
    if !docked || (!pilots.is_empty() && keys.any_pressed(keyed)) {
        commands.remove_resource::<Approach>();
        return;
    }
    let pose = stands.translation + approach.pad;
    let over = pose + Vec3::Y * APPROACH_HIGH;
    // Over the decks the pads are near enough to be felt for again.
    if !approach.down && at.translation.distance(over) < 1.0 {
        if let (Ok(hull), Some(shape)) = (hulls.get(rig.hull), crate::craft::starship::laid_out()) {
            let ours = |e: Entity| colliders.get(e).is_ok_and(|of| of.body == rig.root);
            if let Some((heading, pose)) = berth(&spatial, &ours, *hull, shape, stands.translation)
            {
                approach.heading = heading;
                approach.pad = pose.translation - stands.translation;
            }
        }
        approach.down = true;
    }
    let target = match approach.down {
        true => pose,
        false if at.translation.y < over.y - 5.0 => at.translation.with_y(over.y),
        false => over,
    };
    let off = target - at.translation;
    let left = off.length();
    let dt = time.delta_secs();
    if left > 1e-3 {
        let pace = (left * APPROACH_EASE).clamp(3.0, APPROACH_PACE);
        at.translation += off / left * (pace * dt).min(left);
    }
    let across = (over - at.translation).xz();
    let wanted = match approach.down || across.length() < APPROACH_HIGH {
        true => approach.heading,
        false => (-across.x).atan2(-across.y),
    };
    let gap = (wanted - ship.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    let turn = ship.flight.turn * dt;
    ship.heading += gap.clamp(-turn, turn);
    ship.velocity = Vec3::ZERO;
    if approach.down && left < 0.3 && gap.abs() < 0.01 {
        at.translation = pose;
        ship.heading = approach.heading;
        if launch.land() {
            commands.remove_resource::<Approach>();
        }
    }
}

/// Where the ship, its hull at `hull` in its root, sets down on Meridian
/// standing at `stands`: over a pad pair nearest the cantina whose decks all
/// its feet reach, its heading and its root's pose.
pub fn berth(
    spatial: &avian3d::prelude::SpatialQuery,
    ours: &dyn Fn(Entity) -> bool,
    hull: Transform,
    shape: &crate::craft::starship::Shape,
    stands: Vec3,
) -> Option<(f32, Transform)> {
    let door = crate::places::station::door().unwrap_or(Vec3::ZERO);
    let spots = (crate::places::station::berths().into_iter())
        .map(|pad| (pad.deck, (-pad.out.x).atan2(-pad.out.z)));
    let poses = spots.flat_map(|(spot, facing)| {
        let deck = stands + spot;
        (0..BERTH_TURNS).map(move |n| {
            let heading = facing + std::f32::consts::TAU * n as f32 / BERTH_TURNS as f32;
            let mut pose = Transform::from_translation(deck + Vec3::Y * BERTH_OVER)
                .with_rotation(Quat::from_rotation_y(heading));
            let middle = pose.mul_transform(hull).transform_point(Vec3::new(
                shape.middle.x,
                shape.sole,
                shape.middle.y,
            ));
            pose.translation += (deck - middle).with_y(0.0);
            (heading, pose)
        })
    });
    let mut poses = poses.peekable();
    let first = poses.peek().copied();
    let floor = stands.y + door.y + BERTH_FLOOR;
    let found = poses.find(|(_, pose)| {
        crate::craft::launch::footed(spatial, ours, hull, *pose, BERTH_OVER + BERTH_REACH)
            .is_some_and(|ground| ground <= floor)
    });
    match found {
        Some((_, pose)) => info!(
            "space: set down {:.0} m from the cantina's door",
            (pose.translation - stands - door).xz().length()
        ),
        None => warn!("space: no pads by the cantina have room for the ship's feet"),
    }
    found.or(first)
}

/// C, flying, sets a course for the mark nearest ahead, or lets one go: the
/// ship is flown there, out of the air on the drive. A or D let it go, and
/// it is done by a station or come into a planet's air. J lights the drive
/// out of the air or lets it go; it drops out in the air or by a station.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn steer(
    keys: Res<ButtonInput<KeyCode>>,
    mut drive: ResMut<Drive>,
    (space, globe, bodies): (Res<Space>, Res<Globe>, Option<Res<Bodies>>),
    docking: Option<Res<crate::places::station::Docking>>,
    chart: Option<Res<crate::world::system_map::View>>,
    (pilots, starship): (
        Query<(), With<crate::craft::ship::Aboard>>,
        Query<
            &Transform,
            (
                With<crate::craft::starship::Starship>,
                Without<crate::craft::ship::Parked>,
            ),
        >,
    ),
    flown: Query<&Transform, (With<Followed>, With<crate::craft::ship::Ship>)>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut course: ResMut<Course>,
    mut was_out: Local<bool>,
) {
    let ship = flown.single().ok().or_else(|| starship.single().ok());
    let at = (space.at).or_else(|| ship.map(|t| globe.out(t.translation)));
    // The starship flies its course with its helm left too, and out of the
    // air holds still.
    let unmanned =
        pilots.is_empty() && (starship.is_empty() || (space.at.is_none() && course.0.is_none()));
    let (Some(at), Some(bodies), false) = (at, bodies, unmanned) else {
        if course.0.is_some() {
            course.0 = None;
        }
        if drive.0 {
            drive.0 = false;
        }
        *was_out = false;
        return;
    };
    let out = space.at.is_some();
    let went = std::mem::replace(&mut *was_out, out);
    let docked = docking.is_some_and(|d| d.zone.is_some());
    let charted = chart.as_ref().is_some_and(|c| c.open);
    let berthing = course.0 == Some(Bearing::Station);
    if course.0.is_some()
        && ((docked && !berthing)
            || (went && !out)
            || keys.any_just_pressed([KeyCode::KeyA, KeyCode::KeyD]))
    {
        course.0 = None;
    }
    if drive.0 && (docked || !out) {
        drive.0 = false;
    } else if out && !docked && !charted && !pilots.is_empty() && keys.just_pressed(KeyCode::KeyJ) {
        drive.0 = !drive.0;
    } else if out && !went && !docked && course.0.is_some() {
        drive.0 = true;
    }
    if !keys.just_pressed(KeyCode::KeyC) || charted || pilots.is_empty() {
        return;
    }
    if course.0.take().is_some() {
        return;
    }
    let Ok(eye) = eye.single() else {
        return;
    };
    course.0 = nearest_ahead(&bodies, &globe, at, eye.forward().as_vec3());
    if course.0.is_some() && out && !docked {
        drive.0 = true;
    }
}

/// The mark nearest the way `ahead` (in the world) from `at`, passing over
/// the planet the world is on within its own radius of it.
pub fn nearest_ahead(bodies: &Bodies, globe: &Globe, at: DVec3, ahead: Vec3) -> Option<Bearing> {
    Bearing::all(bodies)
        .filter_map(|bearing| {
            let (centre, radius) = bearing.lies(bodies)?;
            let under =
                bearing == Bearing::Body(globe.body) && (at - centre).length() < radius * 2.0;
            let way = globe.turned((centre - at).try_normalize()?);
            (!under).then(|| (bearing, way.dot(ahead)))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(bearing, _)| bearing)
}

/// Metres up over which, climbing, the ball is laid over all the ground, and
/// seconds it takes to give way to the ground once that is in, coming down.
const LAID_OVER: (f32, f32) = (15_000.0, 19_500.0);
const GIVES_WAY: f32 = 1.5;
/// Metres up over which the ball comes to be drawn at all, past the streamed
/// ground's edge, and metres off at that edge it is drawn from.
const PAST_EDGE: (f32, f32) = (150.0, 500.0);
const EDGE_FROM: f32 = 40_000.0;

/// Metres up over which the moon comes to light the ball, as it does the
/// ground and the cloud near.
const MOON_TO: (f32, f32) = (40_000.0, 120_000.0);

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of the ground in the air the ball is laid over, and whether the
/// ground is still to come in after it was out of it.
#[derive(Default)]
struct Over {
    share: f32,
    owed: bool,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw(
    (globe, time): (Res<Globe>, Res<Time>),
    sectors: Res<Sectors>,
    bodies: Res<Bodies>,
    mut space: ResMut<Space>,
    whole: Option<Res<WholeLand>>,
    (afar, ground): (
        Res<crate::world::afar::Afar>,
        Option<Res<crate::world::terrain::stream::Stream>>,
    ),
    (day, between): (Res<crate::world::sky::Day>, Res<GlobalAmbientLight>),
    eye: Query<&Transform, (With<Eye>, Without<Drawn>)>,
    anchor: Query<&Transform, (With<Followed>, Without<Drawn>)>,
    mut drawn: Query<
        (
            &mut Transform,
            &mut Visibility,
            &MeshMaterial3d<Globed>,
            &Drawn,
            Has<Shell>,
        ),
        With<Drawn>,
    >,
    mut looks: ResMut<Assets<Globed>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut over: Local<Over>,
    mut gizmos: Gizmos,
) {
    let mut hide = |space: &mut ResMut<Space>| {
        for (_, mut seen, ..) in &mut drawn {
            seen.set_if_neq(Visibility::Hidden);
        }
        if space.ball.is_some() {
            space.ball = None;
        }
    };
    let Ok(eye) = eye.single() else {
        hide(&mut space);
        return;
    };
    let at = eye.translation;
    let body = &bodies.0[globe.body.min(bodies.0.len() - 1)];
    // Seen from the eye's own place, not the ship's: the eye stands off it.
    let out = match (space.at, anchor.single()) {
        (Some(ship), Ok(anchor)) => Some(ship + globe.planetward(at - anchor.translation)),
        _ => None,
    };
    let from = out.unwrap_or_else(|| globe.out(at));
    let up = ((from - body.centre).length() - body.radius) as f32;
    // In the air the ground is bent about the eye, whose up is the world's;
    // the ball lies past where it is drawn to, and over it all near the top.
    let in_air = out.is_none();
    over.owed |= !in_air;
    if over.owed && in_air {
        over.owed = !ground.is_none_or(|ground| ground.laid_at(at));
    }
    let least = smooth(LAID_OVER.0, LAID_OVER.1, up);
    let wanted = if over.owed { 1.0 } else { least };
    let by = time.delta_secs() / GIVES_WAY;
    over.share = (over.share + (wanted - over.share).clamp(-by, by)).max(least);
    if in_air && (up < PAST_EDGE.0 || !body.mapped) {
        hide(&mut space);
        return;
    }
    let axes = match in_air {
        false => [Vec3::X, Vec3::Y, Vec3::Z].map(|way| globe.planetward(way)),
        true => {
            let up = (from - body.centre).normalize();
            let east = globe.planetward(Vec3::X);
            let east = (east - up * east.dot(up)).normalize();
            [east, up, east.cross(up)]
        }
    };
    let placed = |body: &Body| {
        let (to, scale) = drawn_at(body.centre - from);
        let turned = Vec3::from_array(axes.map(|axis| to.dot(axis) as f32));
        (at + turned, (body.radius * scale) as f32, scale as f32)
    };
    let (centre, _, scale) = placed(body);
    let ball = match in_air {
        true => None,
        false => Some(Ball { centre, scale }),
    };
    if space.ball != ball {
        space.ball = ball;
    }
    let near = up < LAID_TO;
    let under_sky = crate::world::cloud_map::layer_share(f64::from(up)) > 0.0;
    // A little less than whole, and so blended over what is drawn.
    let share = match (in_air, near) {
        (true, _) => over.share.min(0.999) * smooth(PAST_EDGE.0, PAST_EDGE.1, up),
        (false, true) => 0.999,
        (false, false) => 1.0,
    };
    let edge = match in_air {
        // Further off as it comes in, rather than all at once.
        true => EDGE_FROM + 200_000.0 * (1.0 - smooth(PAST_EDGE.0, PAST_EDGE.1, up)),
        false => 0.0,
    };
    let (centre, radius, _) = placed(&bodies.0[0]);
    // Each ball's ground is read in its own axes, as it is turned in space.
    let own_axes = |body: usize| {
        let spun = match body {
            0 => crate::world::spin::turn(-crate::world::spin::now()),
            _ => DQuat::IDENTITY,
        };
        axes.map(|axis| (spun * axis).as_vec3())
    };
    // The Sun's, as bright to the eye however far it has opened.
    let sun = (day.sun()).extend(light_consts::lux::RAW_SUNLIGHT / day.gain());
    for (mut at, mut seen, material, &Drawn(n), shell) in &mut drawn {
        let own = n == globe.body && !shell;
        // In the air only the ball under it is laid over the ground.
        if in_air && !own {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        }
        seen.set_if_neq(Visibility::Inherited);
        let body = &bodies.0[n];
        let (centre, radius, _) = placed(body);
        let wide = match shell {
            true => radius * SHELL,
            false => radius,
        };
        at.set_if_neq(Transform::from_translation(centre).with_scale(Vec3::splat(wide)));
        let Some(look) = looks.get(&material.0) else {
            continue;
        };
        let picture = whole.as_ref().filter(|_| body.mapped).map(|w| &w.0);
        let axis = own_axes(n);
        let laid = [
            centre.extend(radius),
            axis[0].extend(if own && near { up.max(1.0) } else { 0.0 }),
            axis[1].extend(between.brightness),
            (-axis[2]).extend(edge),
            sun,
            Vec4::new(
                f32::from(u8::from(picture.is_some())),
                f32::from(u8::from(shell)),
                f32::from(u8::from(n == globe.body)),
                if own { share } else { 1.0 },
            ),
            day.moon().extend(match own {
                true => day.by_moon() * (1.0 - smooth(MOON_TO.0, MOON_TO.1, up)),
                false => 0.0,
            }),
        ];
        crate::base::held::put_all(&mut buffers, &look.look, &laid);
        let (is_over, is_under) = (own && near, own && under_sky);
        let bound = (look.whole.as_ref(), look.over, look.under_sky);
        if (bound != (picture, is_over, is_under) || (own && body.mapped && afar.fresh))
            && let Some(mut look) = looks.get_mut(&material.0)
        {
            look.whole = picture.cloned();
            (look.over, look.under_sky) = (is_over, is_under);
        }
    }

    // Home, a ring stood a little off the ball, out of the air.
    if in_air {
        return;
    }
    let lifted = radius * 1.002;
    let place = |way: &DVec3| centre + globe.turned_ground(*way) * lifted;
    let up = (from.length() - bodies.0[0].radius) as f32;
    let shown = ((up - RING_FROM) / (RING_TO - RING_FROM)).clamp(0.0, 1.0);
    if shown > 0.0 {
        let line = HOME_LINE.with_alpha(HOME_LINE.alpha() * shown);
        gizmos.linestrip(sectors.home.iter().map(place), line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows carry what was code: home, Ochre and the Moon in their order
    /// with their sizes, places and pulls, and each look within half a byte
    /// of a channel of the colours it was drawn in.
    #[test]
    fn the_bodies_are_their_rows_as_they_were_in_code() {
        let globe = Globe::starter();
        let bodies = Bodies::of(&globe);
        let keys: Vec<_> = bodies.0.iter().map(|body| body.key).collect();
        assert_eq!(keys, ["home", "ochre", "moon"]);
        assert_eq!(row("home").radius_m, crate::world::planet::RADIUS);
        assert_eq!(row("home").spin.unwrap().day_seconds, 1_200.0);
        assert_eq!(ochre_at(), DVec3::new(330e6, 90e6, -210e6));
        assert_eq!(bodies.0[2].centre, crate::world::moon::at(0.5));
        assert_eq!(crate::world::moon::month_days(), 7.0);
        assert_eq!(
            crate::world::sky::sunlight(),
            light_consts::lux::RAW_SUNLIGHT
        );
        let pulls: Vec<_> = bodies
            .0
            .iter()
            .map(|body| (body.radius, body.gravity, body.landable))
            .collect();
        assert_eq!(
            pulls,
            [
                (6_371_000.0, 9.81, true),
                (3_390_000.0, 3.71, true),
                (1_737_400.0, 1.62, false)
            ]
        );
        let v = |r, g, b, w| Vec4::new(r, g, b, w);
        let was = [
            [
                v(1.0, 0.0, 0.0, 0.0),
                Vec4::ZERO,
                Vec4::ZERO,
                Vec4::ZERO,
                v(0.005, 0.022, 0.056, 0.0),
                v(0.03, 0.16, 0.2, 0.0),
                v(0.85, 0.89, 0.93, 0.82),
                v(0.28, 0.52, 1.0, 1.0),
                v(1.0, 0.45, 0.2, 0.0),
                v(0.92, 0.93, 0.95, 0.5),
            ],
            [
                v(0.0, 1.0, 1.0, 7.3),
                v(0.2, 0.085, 0.045, 0.0),
                v(0.52, 0.27, 0.14, 0.0),
                v(0.13, 0.06, 0.04, 0.0),
                Vec4::ZERO,
                Vec4::ZERO,
                v(0.88, 0.84, 0.8, 0.9),
                v(0.85, 0.55, 0.38, 0.45),
                v(0.35, 0.5, 0.9, 0.0),
                v(0.6, 0.4, 0.27, 0.7),
            ],
            [
                v(0.0, 1.6, 0.0, 3.1),
                v(0.075, 0.072, 0.07, 0.0),
                v(0.2, 0.195, 0.185, 0.0),
                v(0.11, 0.105, 0.1, 0.0),
                Vec4::ZERO,
                Vec4::ZERO,
                v(0.0, 0.0, 0.0, 2.0),
                Vec4::ZERO,
                Vec4::ZERO,
                v(0.0, 0.0, 0.0, 2.0),
            ],
        ];
        for (body, was) in bodies.0.iter().zip(was) {
            let s = &body.surface;
            let now = [
                s.kind, s.low, s.high, s.accent, s.deep, s.shallows, s.ice, s.air, s.dusk, s.cloud,
            ];
            for (now, was) in now.into_iter().zip(was) {
                assert!(
                    now.abs_diff_eq(was, 0.5 / 255.0 + 1e-6),
                    "{}: {now} for {was}",
                    body.key
                );
            }
        }
        assert_eq!(
            bodies.0.iter().map(|body| body.mapped).collect::<Vec<_>>(),
            [true, false, false]
        );
    }

    #[test]
    fn the_pull_and_air_are_the_nearest_bodys_and_thin_out_with_height() {
        let globe = Globe::starter();
        let bodies = Bodies::of(&globe);
        let ground = |up: f64| DVec3::Y * (bodies.0[0].radius + up);
        let at_ground = bodies.near(ground(0.0)).unwrap();
        assert!((at_ground.pull - DVec3::NEG_Y * 9.81).length() < 1e-6);
        assert_eq!(at_ground.air, 1.0);
        let high = bodies.near(ground(10_000.0)).unwrap();
        assert!(high.air > 0.0 && high.air < 1.0 && high.pull.length() < 9.81);
        assert_eq!(bodies.near(ground(f64::from(SPACE_AT))).unwrap().air, 0.0);
        let over_ochre = ochre_at() - ochre_at().normalize() * (ochre_radius() + 1_000.0);
        let ochre = bodies.near(over_ochre).unwrap();
        assert!((ochre.pull.normalize() - ochre_at().normalize()).length() < 1e-9);
        assert!(ochre.pull.length() < 3.71 && ochre.pull.length() > 3.6);
        let between = bodies.near(ochre_at() * 0.5).unwrap();
        assert!(between.air == 0.0 && between.pull.length() < 1e-2);
    }

    #[test]
    fn home_is_put_away_but_not_what_is_the_ships_and_comes_out_again() {
        use bevy::ecs::entity_disabling::Disabled;
        let mut world = World::new();
        world.spawn((Followed, Transform::default()));
        let far = Transform::from_xyz(0.0, 0.0, ITS_OWN * 2.0);
        let city = world.spawn(far).id();
        let preview = world.spawn((far, crate::world::anchor::Unmoored)).id();
        stow(&mut world);
        assert!(world.get::<Disabled>(city).is_some());
        assert!(world.get::<Disabled>(preview).is_none());
        bring_out(&mut world);
        assert!(world.get::<Disabled>(city).is_none());
    }

    /// Further is still drawn further, and near is drawn as it is.
    #[test]
    fn planets_far_off_are_drawn_nearer_in_their_order() {
        assert_eq!(squeezed(FAR * 0.5), FAR * 0.5);
        let mut last = 0.0;
        for away in [1e5, 5e5, 6e5, 7e6, 4e8, 4e11] {
            let drawn = squeezed(away);
            assert!(drawn > last && drawn <= away);
            last = drawn;
        }
    }

    /// A moon behind a planet is drawn behind it, each as wide as it is seen.
    #[test]
    fn a_moon_behind_a_planet_is_drawn_behind_it() {
        let way = DVec3::new(0.6, 0.0, 0.8);
        let (planet, planet_r) = (way * 4e8, 6.4e6);
        let (moon, moon_r) = (way * 7.84e8, 1.74e6);
        let (planet_at, planet_scale) = drawn_at(planet);
        let (moon_at, moon_scale) = drawn_at(moon);
        assert!(
            planet_at.length() + planet_r * planet_scale < moon_at.length() - moon_r * moon_scale
        );
        assert!(planet_at.normalize().dot(way) > 1.0 - 1e-12);
        for (at, r, scale, seen) in [
            (planet, planet_r, planet_scale, planet_at),
            (moon, moon_r, moon_scale, moon_at),
        ] {
            assert!((r / at.length() - r * scale / seen.length()).abs() < 1e-12);
        }
    }

    /// Climbing out of Ochre, C never picks Ochre; near the station it picks
    /// the station.
    #[test]
    fn the_world_under_is_not_the_way_on() {
        let globe = Globe::starter();
        let bodies = Bodies::of(&globe);
        let over_ochre = ochre_at() - ochre_at().normalize() * (ochre_radius() + 30_000.0);
        let home = globe.turned((-over_ochre).normalize());
        assert_eq!(
            nearest_ahead(&bodies, &globe, over_ochre, home),
            Some(Bearing::Body(0))
        );
        let mut on_ochre = globe;
        on_ochre.body = 1;
        let down = globe.turned((ochre_at() - over_ochre).normalize());
        assert_ne!(
            nearest_ahead(&bodies, &on_ochre, over_ochre, down),
            Some(Bearing::Body(1)),
            "climbing out of Ochre, it is not the way on"
        );
        let station = crate::places::station::orbit().unwrap();
        let below = station - DVec3::X * 20_000.0;
        let toward = globe.turned((station - below).normalize());
        assert_eq!(
            nearest_ahead(&bodies, &globe, below, toward),
            Some(Bearing::Station)
        );
    }

    /// Clearance is from the nearest planet, and only a planet the world is
    /// not on holds a ship at the top of its air.
    #[test]
    fn a_ship_is_held_off_the_dry_world() {
        let globe = Globe::starter();
        let bodies = Bodies::of(&globe);
        let over_home = DVec3::Y * (globe.planet.radius + 50_000.0);
        assert!((bodies.clearance(over_home) - 50_000.0).abs() < 1e-3);
        assert!(bodies.under(over_home, 18_000.0, 0).is_none());
        assert!(bodies.under(over_home, 60_000.0, 1).is_some());
        let way = ochre_at().normalize();
        let over_ochre = ochre_at() - way * (ochre_radius() + 10_000.0);
        assert!((bodies.clearance(over_ochre) - 10_000.0).abs() < 1e-3);
        let (n, body, outward) = bodies.under(over_ochre, 18_000.0, 0).unwrap();
        assert_eq!((n, body.name), (1, "Ochre"));
        assert!(bodies.under(over_ochre, 18_000.0, 1).is_none());
        assert!(outward.dot(-way) > 0.999);
    }

    #[test]
    fn a_picture_out_of_the_air_is_of_where_it_is_over_the_planet() {
        let globe = Globe::starter();
        let mut space = Space::default();
        let low = Vec3::new(10.0, 3_500.0, -20.0);
        assert_eq!(space.enter(&globe, low), low);
        assert_eq!(space.lift(&globe, low), Vec3::ZERO);
        let high = Vec3::new(900.0, 400_000.0, -300.0);
        let at = space.enter(&globe, high);
        assert_eq!(at.y, SEA + SPACE_AT);
        assert!((at + space.lift(&globe, at)).distance(high) < 1.0);
    }
}
