//! The banner on a flag staff: painted in the colours of the faction holding
//! its town, hung from the bar the kit draws on the staff, and moved on the
//! cloth beat.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::Image;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use rareicon_world::estate::Rebuilt;
use rareicon_world::faction::{Held, Heraldry, Holding, factions};
use rareicon_world::generated::{self, Generated};
use rareicon_world::settlement::{RowId, Settlement, SettlementRow, settlements};
use rareicon_world::sizing::{BANNER, FLAG_STAFF};

use crate::iso::{self, K};
use crate::scenery::cloth::Cloth;

/// The kit piece a banner is hung on.
pub(crate) const STAFF: &str = "flag_staff";

/// Across the cloth, in tiles: the wall banner's width.
const WIDE: f32 = 0.72;

/// South of the staff's middle, in tiles: in front of the bar, which is
/// drawn on the staff's south side.
const BEFORE_THE_BAR: f32 = 0.12;

/// Up from the bar's foot, in tiles: the cloth is wrapped over it, and the
/// bar shows above.
const OVER_THE_BAR: f32 = 0.03;

/// Toward the camera from the staff's foot: past the staff's own card, which
/// the kit stands there a little nearer than the ground.
const NEARER: f32 = 0.08;

/// Pixels deep the swallow tail is cut at its middle.
const TAIL: i32 = 6;

/// Either side of the art, in pixels, for the tail to swing into.
const MARGIN: f32 = 4.0;

/// A banner's poses a second, a wall's and a pole's alike.
pub(crate) const RATE: f32 = 12.0;

/// In the order the shader reads them: the tail's swing in pixels at the
/// strongest wind, how fast the wave runs down the cloth, rows to a radian of
/// it, and how far the tail leans the way the wind blows across the screen,
/// as a share of the swing.
const MOTION: Vec4 = Vec4::new(3.5, 4.2, 5.0, 0.5);

/// How much of its colour the shaded side of a fold keeps; the lit side
/// gains as much as this loses, or less.
const FOLD: f32 = 0.8;

pub struct FlagPlugin;

impl Plugin for FlagPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<FlagMaterial>::default())
            .add_systems(Startup, ready)
            .add_systems(
                Update,
                (take_down, hang, dress)
                    .chain()
                    .after(Holding)
                    // A staff stands on the ground, which is laid over the drainage.
                    .run_if(crate::world::ground_ready),
            );
    }
}

/// A banner, on its own entity, over the staff at `at` in tiles, in the
/// colours of the faction `flies`.
#[derive(Component, Debug, Clone, Copy)]
#[require(Transform, Visibility)]
pub struct Banner {
    pub at: Vec2,
    pub flies: RowId,
}

/// The settlement a banner flies in: it goes when the settlement does.
#[derive(Component, Debug)]
#[relationship(relationship_target = Banners)]
pub struct FliesIn(pub Entity);

/// The banners flying in a settlement.
#[derive(Component, Debug, Default)]
#[relationship_target(relationship = FliesIn, linked_spawn)]
pub struct Banners(Vec<Entity>);

/// On a settlement once its staffs are hung: a generated place's row is not
/// always there the frame its settlement is.
#[derive(Component)]
struct Hung;

/// A material a faction, each painted once in its heraldry.
#[derive(Resource)]
pub(crate) struct Flags {
    materials: HashMap<RowId, Handle<FlagMaterial>>,
    cut: Cut,
}

impl Flags {
    /// A banner of `flies` on the staff at `at` in tiles, on `ground`: its
    /// card and the material it is painted with.
    pub(crate) fn banner(
        &self,
        at: Vec2,
        ground: f32,
        flies: RowId,
    ) -> Option<(Mesh, Handle<FlagMaterial>)> {
        let material = self.materials.get(&flies)?.clone();
        let cloth = Cloth::hung_at(RATE, at.floor().as_ivec2());
        Some((self.cut.mesh(at, ground, cloth), material))
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct FlagMaterial {
    /// See [`MOTION`].
    #[uniform(0)]
    pub motion: Vec4,
    /// The art's width and height in pixels, the margin either side of it,
    /// and [`FOLD`].
    #[uniform(1)]
    pub art: Vec4,
    #[texture(2)]
    pub banner: Handle<Image>,
}

impl Material for FlagMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Mask(0.5)
    }

    /// The prepass would draw the whole card, margin and all, into depth.
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(5),
        ])?];
        Ok(())
    }
}

const SHADER: Handle<Shader> = uuid_handle!("c3f1a8e2-6d47-4b9e-a215-7e0d94b6f3c8");

/// A banner's art as the camera sees it: a cloth facing south, its top
/// falling to the right as the bar does.
#[derive(Clone, Copy)]
struct Cut {
    wide: i32,
    long: i32,
    /// Pixels down per pixel across.
    fall: f32,
}

impl Cut {
    fn of_the_view() -> Self {
        let (right, up) = (iso::view() * Vec3::X, iso::view() * Vec3::Y);
        let east = iso::scene(Vec2::X, 0.0) - iso::scene(Vec2::ZERO, 0.0);
        let high = iso::scene(Vec2::ZERO, 1.0) - iso::scene(Vec2::ZERO, 0.0);
        Self {
            wide: (WIDE * east.dot(right) * K).round() as i32,
            long: (BANNER * high.dot(up) * K).round() as i32,
            fall: -east.dot(up) / east.dot(right),
        }
    }

    fn top(&self, x: i32) -> i32 {
        (x as f32 * self.fall).floor() as i32
    }

    fn high(&self) -> i32 {
        self.top(self.wide - 1) + self.long
    }

    /// Where the cloth ends down column `x`: the swallow tail.
    fn end(&self, x: i32) -> i32 {
        let middle = (self.wide - 1) as f32 / 2.0;
        let out = (x as f32 - middle).abs() / middle;
        self.long - TAIL + (TAIL as f32 * out).round() as i32
    }

    fn paint(&self, heraldry: &Heraldry) -> Vec<[u8; 4]> {
        let (w, h) = (self.wide, self.high());
        let mut art = vec![[0u8; 4]; (w * h) as usize];
        let middle = (w - 1) as f32 / 2.0;
        let long = self.long as f32;
        for x in 0..w {
            let end = self.end(x);
            let out = (x as f32 - middle).abs();
            for v in 0..end {
                let star = out <= 1.0 && (v as f32) >= long * 0.2 && (v as f32) < long * 0.2 + 3.0;
                let rise = long * 0.42 + out * 0.9;
                let chevron = (v as f32) >= rise && (v as f32) < rise + 3.0;
                let [r, g, b] = if x == 0 || x == w - 1 || v == end - 1 {
                    heraldry.hem
                } else if star || chevron {
                    heraldry.device
                } else {
                    heraldry.field
                };
                art[((self.top(x) + v) * w + x) as usize] = [r, g, b, 255];
            }
        }
        art
    }

    /// The card's corners about the staff at `at`, in tiles, standing on
    /// `ground`, with the pixel of the art its bar holds: the top of its middle
    /// column.
    fn corners(&self, at: Vec2, ground: f32) -> [Vec3; 4] {
        let view = iso::view();
        let (right, up, back) = (view * Vec3::X, view * Vec3::Y, view * Vec3::Z);
        let foot = iso::on_the_grid(iso::scene(at, ground));
        let bar = iso::scene(
            at - Vec2::Y * BEFORE_THE_BAR,
            ground + FLAG_STAFF + OVER_THE_BAR,
        ) - foot;
        let held = (self.wide / 2) as f32;
        let left = (bar.dot(right) * K).round() - held - MARGIN;
        let top = (bar.dot(up) * K).round() + self.top(self.wide / 2) as f32;
        let (across, down) = (self.wide as f32 + MARGIN * 2.0, self.high() as f32);
        [(0.0, 0.0), (across, 0.0), (across, down), (0.0, down)]
            .map(|(x, y)| foot + right * ((left + x) / K) + up * ((top - y) / K) + back * NEARER)
    }

    fn mesh(&self, at: Vec2, ground: f32, cloth: Cloth) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            self.corners(at, ground)
                .map(|corner| corner.to_array())
                .to_vec(),
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[cloth.offset, cloth.rate, 0.0, 1.0]; 4],
        )
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
    }
}

/// Every staff in a settlement's row, in tiles.
fn staffs(row: &SettlementRow) -> Vec<Vec2> {
    row.props
        .iter()
        .filter(|prop| prop.piece == STAFF)
        .map(|prop| prop.at)
        .collect()
}

fn ready(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<FlagMaterial>>,
    mut shaders: ResMut<Assets<Shader>>,
    mut meshes: ResMut<Assets<Mesh>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!("{}{}", iso::shader_constants(), include_str!("flag.wesl")),
            "rareicon/scenery/flag.wesl",
        ),
    );
    let cut = Cut::of_the_view();
    let materials = factions()
        .iter()
        .map(|faction| {
            let banner = images.add(Image::new(
                Extent3d {
                    width: cut.wide as u32,
                    height: cut.high() as u32,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                cut.paint(&faction.heraldry).concat(),
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            ));
            let material = materials.add(FlagMaterial {
                motion: MOTION,
                art: Vec4::new(cut.wide as f32, cut.high() as f32, MARGIN, FOLD),
                banner,
            });
            (faction.id, material)
        })
        .collect::<HashMap<RowId, Handle<FlagMaterial>>>();
    // A banner drawn once under the cover, so its pipeline is compiled
    // there and not on the frame the first staff comes into sight.
    if let Some(material) = materials.values().next() {
        let card = cut.mesh(Vec2::ZERO, 0.0, Cloth::hung_at(RATE, IVec2::ZERO));
        crate::rehearse::stage(
            &mut commands,
            rehearsing.as_deref(),
            meshes.add(card),
            material.clone(),
        );
    }
    commands.insert_resource(Flags { materials, cut });
}

/// A town's banners struck, to be hung again from what it now is: one that
/// fell to another faction, or was swapped.
fn take_down(
    mut commands: Commands,
    mut rebuilt: MessageReader<Rebuilt>,
    fell: Query<Entity, (Changed<Held>, With<Hung>)>,
    towns: Query<(Entity, &Settlement), With<Hung>>,
) {
    let swapped: Vec<_> = rebuilt.read().map(|rebuilt| rebuilt.swap.town()).collect();
    let swapped = (!swapped.is_empty())
        .then(|| {
            towns
                .iter()
                .filter(|(_, settlement)| swapped.contains(&settlement.town))
                .map(|(entity, _)| entity)
        })
        .into_iter()
        .flatten();
    for town in fell.iter().chain(swapped) {
        commands
            .entity(town)
            .remove::<Hung>()
            .despawn_related::<Banners>();
    }
}

/// A banner on each staff of every settlement as it comes, baked or laid out
/// round the player, in the colours of whoever holds it now. A town nobody
/// holds flies nothing: its staffs stand bare.
fn hang(
    mut commands: Commands,
    towns: Query<(Entity, &Settlement, &Held, Option<&Generated>), Without<Hung>>,
) {
    for (town, settlement, held, generated) in &towns {
        let flown = |row: &SettlementRow| held.0.map(|holder| (holder, staffs(row)));
        let flown = match generated {
            // Peeked, never laid out here: laid out on the frame, a town
            // whose place had been let go stopped the game for seconds. It is
            // laid out again off the frame by `world::towns`, and hung then.
            Some(generated) => match generated::laid(generated.region) {
                Some(place) => flown(&place.row),
                None => continue,
            },
            None => settlements()
                .iter()
                .find(|row| row.id == settlement.id)
                .and_then(flown),
        };
        for (flies, at) in flown
            .into_iter()
            .flat_map(|(holder, staffs)| staffs.into_iter().map(move |at| (holder, at)))
        {
            commands.spawn((
                Banner { at, flies },
                Cloth::hung_at(RATE, at.floor().as_ivec2()),
                FliesIn(town),
            ));
        }
        commands.entity(town).insert(Hung);
    }
}

/// A banner's card, made again whenever its cloth is retuned, its rate and
/// offset riding on its vertices, or it is to fly another faction's colours.
fn dress(
    mut commands: Commands,
    flags: Res<Flags>,
    mut meshes: ResMut<Assets<Mesh>>,
    changed: Query<Entity, (With<Banner>, Or<(Changed<Cloth>, Changed<Banner>)>)>,
    banners: Query<(&Banner, &Cloth)>,
    mut waiting: Local<Vec<Entity>>,
) {
    waiting.extend(changed.iter());
    waiting.sort_unstable();
    waiting.dedup();
    let mut held = Vec::new();
    for entity in waiting.drain(..) {
        let Ok((banner, cloth)) = banners.get(entity) else {
            continue;
        };
        let Some(material) = flags.materials.get(&banner.flies) else {
            continue;
        };
        // Stood on its ground once that ground is laid, off the frame: the
        // ground under a staff nobody had come near was worked out here, a
        // whole town's staffs in one frame, and a soak caught it at 0.33 s.
        if rareicon_world::laid::height(banner.at.floor().as_ivec2()).is_none() {
            held.push(entity);
            continue;
        }
        let card = flags.cut.mesh(banner.at, iso::ground_at(banner.at), *cloth);
        commands
            .entity(entity)
            .insert((Mesh3d(meshes.add(card)), MeshMaterial3d(material.clone())));
    }
    *waiting = held;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rareford() -> &'static SettlementRow {
        settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("rareford is a row")
    }

    #[test]
    fn rareford_flies_its_banners() {
        assert_eq!(staffs(rareford()).len(), 4);
    }

    fn flying(app: &mut App) -> Vec<(Banner, Cloth, Entity)> {
        app.world_mut()
            .query::<(&Banner, &Cloth, &FliesIn)>()
            .iter(app.world())
            .map(|(banner, cloth, town)| (*banner, *cloth, town.0))
            .collect()
    }

    fn town_with_flags() -> (App, Entity) {
        let mut app = App::new();
        app.add_message::<Rebuilt>()
            .add_plugins(rareicon_world::faction::HoldingPlugin)
            .insert_resource(Flags {
                materials: HashMap::default(),
                cut: Cut::of_the_view(),
            })
            .add_systems(Update, (take_down, hang).chain().after(Holding));
        let row = rareford();
        let town = app
            .world_mut()
            .spawn(Settlement::of(
                row,
                rareicon_world::estate::Town::Row(row.id),
            ))
            .id();
        (app, town)
    }

    #[test]
    fn a_settlement_hangs_its_banners_once_each_on_its_own_beat() {
        let (mut app, town) = town_with_flags();
        app.update();
        app.update();
        let banners = flying(&mut app);
        assert_eq!(banners.len(), 4, "hung {} banners", banners.len());
        assert!(banners.iter().all(|(_, _, of)| *of == town));
        assert!(banners.iter().all(|(_, cloth, _)| cloth.rate == RATE));
        assert!(
            banners
                .iter()
                .all(|(banner, _, _)| banner.flies == RowId::of("rareicon")),
            "Rareford flies another's colours"
        );
        let offsets: Vec<f32> = banners.iter().map(|(_, cloth, _)| cloth.offset).collect();
        assert!(
            offsets.iter().any(|offset| *offset != offsets[0]),
            "every banner beats together"
        );
    }

    #[test]
    fn a_swapped_town_flies_its_banners_afresh() {
        let (mut app, town) = town_with_flags();
        app.update();
        let before: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<Banner>>()
            .iter(app.world())
            .collect();
        let row = rareford();
        app.world_mut().write_message(Rebuilt {
            swap: rareicon_world::estate::Swap::Town {
                town: rareicon_world::estate::Town::Row(row.id),
                style: Default::default(),
            },
            touched: Vec::new(),
        });
        app.update();
        let after = flying(&mut app);
        assert_eq!(after.len(), 4, "{} banners after the swap", after.len());
        assert!(after.iter().all(|(_, _, of)| *of == town));
        assert!(
            app.world_mut()
                .query_filtered::<Entity, With<Banner>>()
                .iter(app.world())
                .all(|banner| !before.contains(&banner)),
            "the old banners still fly"
        );
    }

    #[test]
    fn a_town_that_falls_flies_its_new_holders_colours() {
        let (mut app, town) = town_with_flags();
        app.update();
        let rival = RowId::of("a rival");
        app.world_mut().spawn(rareicon_world::faction::Fallen {
            town: rareicon_world::estate::Town::Row(rareford().id),
            to: rival,
        });
        app.update();
        let banners = flying(&mut app);
        assert_eq!(banners.len(), 4, "{} banners after the fall", banners.len());
        assert!(
            banners
                .iter()
                .all(|(banner, _, of)| banner.flies == rival && *of == town),
            "a banner still flies the old colours"
        );
    }

    #[test]
    fn a_banner_goes_with_its_settlement() {
        let (mut app, town) = town_with_flags();
        app.update();
        app.world_mut().despawn(town);
        app.update();
        assert!(flying(&mut app).is_empty(), "a banner flies over nothing");
        assert_eq!(
            app.world_mut()
                .query_filtered::<(), With<Banner>>()
                .iter(app.world())
                .count(),
            0
        );
    }

    #[test]
    fn the_cloth_is_cut_as_the_kit_draws_a_south_face() {
        let cut = Cut::of_the_view();
        assert!((cut.fall - 0.5).abs() < 1e-3, "the top falls {}", cut.fall);
        assert!((10..=14).contains(&cut.wide), "{} wide", cut.wide);
        assert!((34..=40).contains(&cut.long), "{} long", cut.long);
    }

    #[test]
    fn the_banner_hangs_whole_from_its_bar_and_forks_at_its_tail() {
        let cut = Cut::of_the_view();
        let realm = rareicon_world::faction::faction(RowId::of("rareicon")).expect("no Rareicon");
        let art = cut.paint(&realm.heraldry);
        let at = |x: i32, y: i32| art[(y * cut.wide + x) as usize];
        for x in 0..cut.wide {
            assert_eq!(at(x, cut.top(x))[3], 255, "column {x} is not hung");
            if cut.top(x) > 0 {
                assert_eq!(at(x, cut.top(x) - 1)[3], 0, "column {x} rises over the bar");
            }
        }
        let middle = cut.wide / 2;
        assert!(cut.end(middle) < cut.end(0), "the tail is not forked");
        assert!(
            art.iter().any(|p| p[..3] == realm.heraldry.device),
            "the banner bears nothing"
        );
    }

    #[test]
    fn the_banner_hangs_above_a_riders_head() {
        let cut = Cut::of_the_view();
        let foot = iso::on_the_grid(iso::scene(Vec2::ZERO, 0.0));
        let up = iso::view() * Vec3::Y;
        let [_, _, bottom, _] = cut.corners(Vec2::ZERO, 0.0);
        let head = iso::scene(Vec2::ZERO, rareicon_world::sizing::BODY_WORN) - foot;
        assert!(
            (bottom - foot).dot(up) > head.dot(up),
            "the tail hangs in a rider's face"
        );
    }
}
