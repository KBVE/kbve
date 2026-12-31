//! Character shadows: the base body sheet redrawn flat black and sheared along
//! the ground (a `Transform` cannot shear, so the vertex stage does it), plus a
//! contact pool at the feet. Each caster takes the single brightest light, sun
//! or [`Lamp`]. Only the base body is drawn: clothing layers would stack darker.

use crate::iso::Sprite;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::Image;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::world::daylight::TimeOfDay;
use crate::world::tileset::LIGHT;

/// Contact pool half-width in world pixels; boot width, no wider.
const SPREAD: f32 = 5.5;

/// Ground-plane foreshortening. Must match `tree.rs`, or the two read as
/// different floors.
pub const GROUND_SQUASH: f32 = 0.46;

/// Horizontal offset from the figure's middle; zero while bodies are drawn
/// centred in their cells.
pub const SLIDE: f32 = 0.0;

/// Silhouette alpha out of 255. Matches a tree's: shadow darkness belongs to
/// the sun, not the caster.
const ALPHA: u8 = 104;

/// Pool alpha out of 255. Lighter than the silhouette because the two overlap
/// at the boots.
const POOL_ALPHA: u8 = 60;

/// Shadow length as a fraction of caster height. Long enough for a thirty-pixel
/// figure's shadow to clear its contact pool, which a half does not.
const LENGTH: f32 = 0.8;

/// Small enough to sit under every paper-doll layer, large enough for an f32
/// to hold. The silhouette goes under the pool.
const LAYER_Z_STEP: f32 = 0.00001;
pub const SILHOUETTE_Z: f32 = -3.0 * LAYER_Z_STEP;
pub const POOL_Z: f32 = -2.0 * LAYER_Z_STEP;

#[derive(Resource, Debug)]
pub struct ShadowArt(pub Handle<Image>);

#[derive(Component, Debug)]
pub struct Pool;

/// `memao::cast_shadows` keeps its sheet and atlas cell in step with the body.
#[derive(Component, Debug)]
pub struct Silhouette;

/// What a silhouette is drawn with. Kept on it, and drawn by `iso::shadow` at
/// the caster's feet in the scene: the silhouette itself stays in the rig, in
/// world pixels, where the figure's own places are.
#[derive(Component, Debug)]
pub struct Ink(pub Handle<ShadowMaterial>);

/// The quad it is drawn on, cut for the caster's cell.
#[derive(Component, Debug)]
pub struct Shape(pub Handle<Mesh>);

pub struct ShadowPlugin;

impl Plugin for ShadowPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<ShadowMaterial>()
            .init_resource::<ShadowQuads>()
            .add_systems(PreStartup, build_pool)
            .add_systems(Startup, compile)
            .add_systems(Update, light_casters.in_set(crate::GameSet::Present));
    }
}

/// What a silhouette is drawn with, as data rather than a material: changed
/// every frame a figure steps or the light moves, a material was prepared and
/// bound again for every figure each frame. `iso::shadow` writes it into the
/// drawn shadow's row of `iso::table`, and draws every shadow of a sheet with
/// one `iso::shadow::InkMaterial`.
#[derive(Asset, TypePath, Clone)]
pub struct ShadowMaterial {
    pub ink: Vec4,
    /// Origin in `xy`, size in `zw`, in texture coordinates.
    pub cell: Vec4,
    /// Ground offset per unit of height above the feet: the shear.
    pub throw: Vec4,
    pub sheet: Handle<Image>,
}

/// Put together at startup: the view's constants go in front of the source.
pub(crate) const SHADER: Handle<Shader> = uuid_handle!("e7b2c0f4-1a9d-4e85-b3c6-5d02f81a6e97");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}const TABLE_WIDE: u32 = {}u;\n{}",
                crate::iso::shader_constants(),
                crate::iso::table::WIDE,
                include_str!("shadow.wesl")
            ),
            "rareicon/actor/shadow.wesl",
        ),
    );
}

/// One quad per (cell, ground) size, built on demand: a body drawn on a quad
/// cut for a bigger cell casts a shadow of the empty air beside it.
#[derive(Resource, Debug, Default)]
pub struct ShadowQuads(HashMap<(u32, u32, u32, u32), Handle<Mesh>>);

impl ShadowQuads {
    pub fn of(&mut self, meshes: &mut Assets<Mesh>, cell: u32, ground: u32) -> Handle<Mesh> {
        self.cut(meshes, UVec2::splat(cell), ground, cell / 2)
    }

    /// A cell `size` across and down whose feet stand on row `ground` over
    /// column `foot`: art cut to its own window, neither square nor centred.
    pub fn cut(
        &mut self,
        meshes: &mut Assets<Mesh>,
        size: UVec2,
        ground: u32,
        foot: u32,
    ) -> Handle<Mesh> {
        self.0
            .entry((size.x, size.y, ground, foot))
            .or_insert_with(|| meshes.add(cut_quad(size.as_vec2(), ground as f32, foot as f32)))
            .clone()
    }
}

#[derive(Component, Debug, Default)]
pub struct Caster;

/// The winning light, resolved to a shear. Zero `strength` means no shadow.
#[derive(Component, Debug)]
pub struct Lit {
    pub throw: Vec2,
    pub strength: f32,
}

impl Default for Lit {
    fn default() -> Self {
        Self {
            throw: throw(),
            strength: 1.0,
        }
    }
}

/// Casts shadows only; its glow needs additive light, which the day's
/// multiplying quad cannot do.
#[derive(Component, Debug)]
pub struct Lamp {
    /// Reach in world pixels.
    pub radius: f32,
    /// Strength at its foot, against the noon sun's 1.
    pub strength: f32,
}

impl Default for Lamp {
    fn default() -> Self {
        Self {
            radius: 72.0,
            strength: 0.85,
        }
    }
}

/// Keeps the brightest light per caster. No daylight special case: the sun is
/// at 1 at noon, beyond any lamp.
fn light_casters(
    clock: Res<TimeOfDay>,
    lamps: Query<(&GlobalTransform, &Lamp)>,
    mut casters: Query<(&GlobalTransform, &mut Lit), With<Caster>>,
) {
    let sun = crate::world::daylight::sun_stepped(clock.clock);
    let lamps: Vec<(Vec2, &Lamp)> = lamps
        .iter()
        .map(|(at, lamp)| (at.translation().truncate(), lamp))
        .collect();
    for (at, mut lit) in &mut casters {
        let best = lit_by(at.translation().truncate(), sun, &lamps);

        if lit.throw != best.0 || lit.strength != best.1 {
            lit.throw = best.0;
            lit.strength = best.1;
        }
    }
}

/// Points a silhouette's material at its cell and light. Only a real change is
/// written: a modified material is prepared and uploaded to the GPU again.
pub fn restyle(
    inks: &mut Assets<ShadowMaterial>,
    handle: &Handle<ShadowMaterial>,
    sheet: Option<Handle<Image>>,
    cell: Vec4,
    lit: &Lit,
) {
    let throw = lit.throw.extend(0.0).extend(0.0);
    let tint = ink() * Vec4::new(1.0, 1.0, 1.0, lit.strength);
    let Some(was) = inks.get(handle) else {
        return;
    };
    if sheet.as_ref().is_none_or(|sheet| was.sheet == *sheet)
        && was.cell == cell
        && was.throw == throw
        && was.ink == tint
    {
        return;
    }
    let Some(mut ink) = inks.get_mut(handle) else {
        return;
    };
    if let Some(sheet) = sheet {
        ink.sheet = sheet;
    }
    ink.cell = cell;
    ink.throw = throw;
    ink.ink = tint;
}

/// Ground offset per world pixel of height, away from [`LIGHT`]. Public so tree
/// crowns throw along the same direction.
pub fn throw() -> Vec2 {
    Vec2::new(-LIGHT.x, -LIGHT.y * GROUND_SQUASH) * LENGTH
}

/// The brightest light on a point, as the throw it casts along and how strong
/// it is. Public because a tree is lit by the same lamps a figure is, and two
/// things beside one lamp throwing different ways is what gives the fake away.
pub fn lit_by(at: Vec2, sun: f32, lamps: &[(Vec2, &Lamp)]) -> (Vec2, f32) {
    let mut best = (throw_at(sun), shade(sun));
    for (lamp_at, lamp) in lamps {
        let away = at - *lamp_at;
        if away.length_squared() >= lamp.radius * lamp.radius {
            continue;
        }
        let distance = away.length();
        // Squared falloff, so a lamp has a bright middle and a soft edge rather
        // than a rim where its shadow snaps on.
        let reach = 1.0 - distance / lamp.radius;
        let strength = reach * reach * lamp.strength;
        if strength <= best.1 {
            continue;
        }
        let out = away.normalize_or(Vec2::Y);
        best = (Vec2::new(out.x, out.y * GROUND_SQUASH) * LENGTH, strength);
    }
    best
}

/// The same throw, run out long when the sun is low and pulled in when it is
/// high. A shadow of one length whatever the hour reads as painted on, and a
/// tree and the figure standing under it must be faked the same way or one of
/// them gives the other away. Lamps keep their own length: they do not climb.
pub fn throw_at(sun: f32) -> Vec2 {
    let sun = sun.clamp(0.0, 1.0);
    let by_sun = SHADE_LONG + (SHADE_SHORT - SHADE_LONG) * sun;
    // Handed over gradually, so the long dusk shadow draws back in rather
    // than snapping to the moon's.
    let up = (sun / MOONSET).clamp(0.0, 1.0);
    let up = up * up * (3.0 - 2.0 * up);
    throw() * (MOON_LENGTH + (by_sun - MOON_LENGTH) * up)
}

/// How strongly the sky lights a shadow: the sun, over a floor the moon keeps,
/// so a figure is still stood on the ground after dark. Rises with the sun
/// itself, so dusk and dawn never step.
pub fn shade(sun: f32) -> f32 {
    MOON + (1.0 - MOON) * sun.clamp(0.0, 1.0)
}

const SHADE_LONG: f32 = 1.55;
const SHADE_SHORT: f32 = 0.78;

/// Against the noon sun's 1. Faint, and under a [`Lamp`]'s foot so a lamp still
/// wins beside it.
const MOON: f32 = 0.25;

/// A high moon throws short: the long run belongs to a low sun.
const MOON_LENGTH: f32 = 0.6;

/// Sun strength by which the sun's throw has fully taken over from the moon's.
const MOONSET: f32 = 0.3;

/// A child of its caster so it inherits the rig's pixel snapping. Centred on
/// the feet rather than thrown: it is occlusion, and throwing it opens a gap
/// under the boots.
pub fn pool_bundle(art: &ShadowArt, at: Vec2) -> impl Bundle {
    (
        Pool,
        Sprite::from_image(art.0.clone()),
        Transform::from_xyz(at.x, at.y, POOL_Z),
    )
}

/// CPU copy of the shear in `shadow.wesl`, for tests. Keep the two in step.
#[cfg(test)]
pub fn shear(offset: Vec2, throw: Vec2) -> Vec2 {
    Vec2::new(offset.x + offset.y * throw.x, offset.y * throw.y)
}

/// The cell's corners measured from the feet, which stand `ground` pixels down
/// a cell `size` across and down, over its column `foot`. The shear is applied
/// in the vertex stage.
pub fn cut_quad(size: Vec2, ground: f32, foot: f32) -> Mesh {
    let left = -foot;
    let right = size.x - foot;
    let top = ground;
    let bottom = ground - size.y;

    // Wound and ordered like bevy's `Rectangle`.
    let corners = [
        (Vec2::new(left, top), [0.0, 0.0]),
        (Vec2::new(left, bottom), [0.0, 1.0]),
        (Vec2::new(right, bottom), [1.0, 1.0]),
        (Vec2::new(right, top), [1.0, 0.0]),
    ];

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        corners
            .iter()
            .map(|(at, _)| at.extend(0.0).to_array())
            .collect::<Vec<_>>(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; corners.len()]);
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        corners.iter().map(|(_, uv)| *uv).collect::<Vec<_>>(),
    );
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

pub fn ink() -> Vec4 {
    Vec4::new(0.0, 0.0, 0.0, ALPHA as f32 / 255.0)
}

/// Fades with the light, to its own floor under the moon: the contact is
/// darker than the faint shadow beside it, or the figure hovers after dark.
pub fn occlusion(strength: f32) -> Color {
    const FLOOR: f32 = 0.35;
    let over_moon = ((strength - MOON) / (1.0 - MOON)).clamp(0.0, 1.0);
    let alpha = FLOOR + (1.0 - FLOOR) * over_moon;
    Color::srgba(1.0, 1.0, 1.0, alpha)
}

/// An ellipse `spread` pixels to its rim, `ink` alpha at the centre. No noisy
/// edge like `tree.rs`: at this size noise reads as dirt. [`GROUND_SQUASH`] is
/// fixed so every pool lies on the same floor.
pub fn pool_art(spread: f32, ink: u8) -> Image {
    let radius = Vec2::new(spread, spread * GROUND_SQUASH);
    // A clear pixel of margin so the rim is never cut square.
    let width = (radius.x * 2.0).ceil() as u32 + 2;
    let height = (radius.y * 2.0).ceil() as u32 + 2;
    let middle = Vec2::new(width as f32, height as f32) / 2.0;

    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let away = ((at - middle) / radius).length();
            // Squared falloff: linear is a cone and reads as a spotlight.
            let depth = (1.0 - away * away).clamp(0.0, 1.0) * ink as f32;
            data.extend_from_slice(&[0, 0, 0, depth as u8]);
        }
    }

    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn build_pool(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(ShadowArt(images.add(pool_art(SPREAD, POOL_ALPHA))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shadow_is_beneath_the_figure() {
        assert!(SILHOUETTE_Z < POOL_Z);
        assert!(POOL_Z < 0.0);
    }

    /// The light comes from up and to the left.
    #[test]
    fn the_shadow_falls_away_from_the_light() {
        let offset = throw();
        assert!(
            offset.x > 0.0,
            "light is from the left, shadow went {offset}"
        );
        assert!(offset.y < 0.0, "light is from above, shadow went {offset}");
        // And it slides further than it climbs, because it is lying down.
        assert!(offset.y.abs() < offset.x.abs() / GROUND_SQUASH);
    }

    #[test]
    fn the_pool_is_only_the_contact() {
        assert!(SPREAD * 2.0 > 10.0, "narrower than the figure's stance");
        assert!(GROUND_SQUASH < 1.0, "a circle is not a floor");
        assert!(POOL_ALPHA < ALPHA, "the contact is drawn under the shadow");
    }

    /// A rotation in place of the shear got this wrong.
    #[test]
    fn the_feet_do_not_move() {
        for cast in [throw(), Vec2::new(-0.4, 0.3), Vec2::ZERO] {
            for across in [-7.0, 0.0, 7.0] {
                let boot = Vec2::new(across, 0.0);
                assert_eq!(shear(boot, cast), boot, "{cast} slid the sole");
            }
        }
    }

    /// A rotation leaves the boots a diagonal sliver.
    #[test]
    fn the_sole_stays_a_footprint() {
        let cast = throw();
        let left = shear(Vec2::new(-7.0, 0.0), cast);
        let right = shear(Vec2::new(7.0, 0.0), cast);
        assert_eq!(left.y, right.y, "the sole came out tilted");
        assert_eq!(right.x - left.x, 14.0, "the sole changed width");
    }

    #[test]
    fn the_head_lands_along_the_throw() {
        let height = 28.0;
        let cast = throw();
        let drawn = shear(Vec2::new(0.0, height), cast);
        assert!(
            (drawn - cast * height).length() < 1e-4,
            "head drew at {drawn}, the throw puts it at {}",
            cast * height
        );
    }

    #[test]
    fn the_quad_is_the_cell_measured_from_the_feet() {
        let mesh = cut_quad(Vec2::splat(64.0), 45.0, 32.0);
        assert_eq!(mesh.indices().unwrap().len(), 6, "two triangles");

        let Some(positions) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!("the quad has no positions");
        };
        let positions = positions.as_float3().expect("positions are 3d");
        assert_eq!(positions.len(), 4);

        let highest = positions.iter().map(|at| at[1]).fold(f32::MIN, f32::max);
        let lowest = positions.iter().map(|at| at[1]).fold(f32::MAX, f32::min);
        assert_eq!(highest, 45.0);
        assert_eq!(lowest, -19.0);
    }

    #[test]
    fn a_cell_cut_off_centre_is_measured_from_its_feet_too() {
        let mesh = cut_quad(Vec2::new(300.0, 200.0), 150.0, 100.0);
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|at| at.as_float3())
            .expect("positions are 3d");
        let left = positions.iter().map(|at| at[0]).fold(f32::MAX, f32::min);
        let right = positions.iter().map(|at| at[0]).fold(f32::MIN, f32::max);
        assert_eq!((left, right), (-100.0, 200.0));
    }

    #[test]
    fn a_tree_and_a_figure_beside_one_lamp_are_thrown_the_same_way() {
        let lamp = Lamp::default();
        let at = Vec2::new(30.0, 0.0);
        let lamps = [(Vec2::ZERO, &lamp)];

        // Deep night: the lamp is the only light there is.
        let (throw, strength) = lit_by(at, 0.0, &lamps);
        assert!(strength > 0.0, "a lamp at arm's length lights nothing");
        assert!(
            throw.x > 0.0,
            "the shadow falls towards the lamp rather than away from it",
        );

        // A tree standing at the same spot is handed the same reading, which is
        // what `canopy::lamplight` writes into its material.
        let (again, also) = lit_by(at, 0.0, &lamps);
        assert_eq!((throw, strength), (again, also));

        // Noon beats it, so the whole grove goes back to the one shared throw.
        let (sunlit, sun) = lit_by(at, 1.0, &lamps);
        assert_eq!(sun, 1.0, "a lamp outshone the noon sun");
        assert_eq!(sunlit, throw_at(1.0), "a sunlit tree is thrown by the sun");
    }

    #[test]
    fn a_lamp_fades_with_distance() {
        let lamp = Lamp::default();
        let reach = |distance: f32| {
            let out = 1.0 - distance / lamp.radius;
            out * out * lamp.strength
        };
        assert!(reach(0.0) > reach(lamp.radius / 2.0));
        assert!(reach(lamp.radius / 2.0) > 0.0);
        assert!(reach(lamp.radius * 0.9) < 0.05);
    }

    fn modified(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<ShadowMaterial>>>()
            .drain()
            .filter(|event| matches!(event, AssetEvent::Modified { .. }))
            .count()
    }

    #[test]
    fn a_still_shadow_is_not_uploaded_again() {
        let mut app = App::new();
        app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<ShadowMaterial>();
        let lit = Lit::default();
        let cell = Vec4::new(0.0, 0.0, 0.25, 0.25);
        let handle = app
            .world_mut()
            .resource_mut::<Assets<ShadowMaterial>>()
            .add(ShadowMaterial {
                ink: ink(),
                cell,
                throw: lit.throw.extend(0.0).extend(0.0),
                sheet: Handle::default(),
            });
        app.update();
        modified(&mut app);

        let restyled = |app: &mut App, cell: Vec4, lit: &Lit| {
            restyle(
                &mut app.world_mut().resource_mut::<Assets<ShadowMaterial>>(),
                &handle,
                None,
                cell,
                lit,
            );
            app.update();
            modified(app)
        };
        assert_eq!(restyled(&mut app, cell, &lit), 0, "nothing moved");
        let dimmer = Lit {
            strength: 0.5,
            ..default()
        };
        assert_eq!(restyled(&mut app, cell, &dimmer), 1, "the light moved");
        let next = Vec4::new(0.25, 0.0, 0.25, 0.25);
        assert_eq!(restyled(&mut app, next, &dimmer), 1, "the frame moved");
        let material = app.world().resource::<Assets<ShadowMaterial>>();
        let drawn = material.get(&handle).expect("still there");
        assert_eq!(drawn.cell, next);
        assert_eq!(drawn.ink.w, ink().w * 0.5);
    }

    #[test]
    fn a_shadow_is_faint_at_night_rather_than_gone() {
        let midnight = shade(0.0);
        assert!(midnight > 0.0, "the shadow went out after dark");
        assert!(midnight < shade(1.0) / 2.0, "the moon cast a noon shadow");
        let lamp = Lamp::default();
        assert!(midnight < lamp.strength, "the moon outshone a lamp's foot");
        assert!(throw_at(0.0).length() > 0.0, "the moon threw nothing");
        assert!(
            throw_at(0.0).length() < throw_at(1.0).length(),
            "the moon threw longer than the noon sun"
        );
    }

    #[test]
    fn dusk_hands_over_to_the_moon_without_a_jump() {
        let steps = 1000;
        for step in 0..steps {
            let sun = step as f32 / steps as f32;
            let next = (step + 1) as f32 / steps as f32;
            let jump = (throw_at(next) - throw_at(sun)).length();
            assert!(jump < 0.01, "the throw jumped {jump} at sun {sun}");
            assert!(shade(next) - shade(sun) < 0.01, "the shade jumped at {sun}");
        }
    }

    #[test]
    fn the_contact_survives_the_night() {
        let midnight = occlusion(shade(0.0)).alpha();
        let noon = occlusion(shade(1.0)).alpha();
        assert!(midnight > 0.0, "the pool went out entirely");
        assert!(midnight < noon, "the pool did not fade at all");
    }

    /// A bare minimum on [`LENGTH`] did not catch the shadow merging into the
    /// pool, so the two are measured against each other.
    #[test]
    fn the_shadow_outreaches_its_own_contact_pool() {
        let reach = (throw() * 30.0).length();
        let pool = SPREAD * 2.0;
        assert!(
            reach > pool,
            "a {reach} shadow cannot show against a {pool} pool"
        );
        assert!(
            LENGTH <= 0.8,
            "too long for the sun the rest of the scene is lit by"
        );
    }
}
